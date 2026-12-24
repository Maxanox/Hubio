/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): Servo shows every answer to a navigation as a page,
//! a file included. The embedder can take one instead, by its headers; the
//! navigation then ends like an answer without content (204).

use std::sync::OnceLock;

use bytes::Bytes;
use futures::TryStreamExt;
use http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, HeaderValue};
use http::{HeaderMap, StatusCode};
use net_traits::http_status::HttpStatus;
use net_traits::request::{Destination, Request};
use net_traits::response::{Response, ResponseBody};
use servo_base::id::WebViewId;
use tokio::sync::mpsc::Sender;

use crate::fetch::methods::{Data, DoneChannel};

/// What could be a file.
pub struct Offer {
    pub webview: Option<WebViewId>,
    /// The address that answered, after the redirections.
    pub url: String,
    pub content_type: Option<String>,
    pub disposition: Option<String>,
    /// Unknown when the answer is compressed: it would be another size.
    pub length: Option<u64>,
}

/// The bytes, in order; `Err`: the rest will not come. Dropping the channel
/// without a `Done` also means so.
pub enum Piece {
    Bytes(Bytes),
    Done,
    Failed(String),
}

type Taker = Box<dyn Fn(Offer) -> Option<Sender<Piece>> + Send + Sync>;
static TAKER: OnceLock<Taker> = OnceLock::new();

/// Who takes the files. Once, at start.
pub fn set_taker(taker: impl Fn(Offer) -> Option<Sender<Piece>> + Send + Sync + 'static) {
    let _ = TAKER.set(Box::new(taker));
}

fn text(headers: &HeaderMap, name: http::HeaderName) -> Option<String> {
    // The names of files are often raw UTF-8 there.
    headers
        .get(name)
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

pub(crate) fn offer(request: &Request, response: &Response) -> Option<Sender<Piece>> {
    let response = response.actual_response();
    if request.destination != Destination::Document ||
        response.is_network_error() ||
        response.status.try_code() != Some(StatusCode::OK)
    {
        return None;
    }
    let headers = &response.headers;
    let encoded = headers.contains_key(http::header::CONTENT_ENCODING);
    TAKER.get()?(Offer {
        webview: request.target_webview_id,
        url: request.current_url().as_str().to_owned(),
        content_type: text(headers, http::header::CONTENT_TYPE),
        disposition: text(headers, CONTENT_DISPOSITION),
        length: (!encoded)
            .then(|| text(headers, CONTENT_LENGTH)?.trim().parse().ok())
            .flatten(),
    })
}

/// The rest of an answer, to the embedder, at its pace.
pub(crate) async fn pour<S, E>(sink: Sender<Piece>, mut body: S)
where
    S: TryStreamExt<Ok = Bytes, Error = E> + Unpin,
    E: std::fmt::Display,
{
    loop {
        let piece = match body.try_next().await {
            Ok(Some(bytes)) => Piece::Bytes(bytes),
            Ok(None) => Piece::Done,
            Err(e) => Piece::Failed(e.to_string()),
        };
        let last = !matches!(piece, Piece::Bytes(_));
        // Nobody listens any more: stopped by the user.
        if sink.send(piece).await.is_err() || last {
            return;
        }
    }
}

/// The same for what is on this machine already.
pub(crate) async fn pour_local(
    sink: Sender<Piece>,
    response: &Response,
    done_chan: &mut DoneChannel,
) {
    let Some(ch) = done_chan else {
        let bytes = match *response.actual_response().body.lock() {
            ResponseBody::Done(ref bytes) => Bytes::copy_from_slice(bytes),
            _ => Bytes::new(),
        };
        let _ = sink.send(Piece::Bytes(bytes)).await;
        let _ = sink.send(Piece::Done).await;
        return;
    };
    loop {
        let piece = match ch.1.recv().await {
            Some(Data::ContentLength(_)) => continue,
            Some(Data::Payload(bytes)) => Piece::Bytes(bytes),
            Some(Data::Done) => Piece::Done,
            Some(Data::Error(e)) => Piece::Failed(format!("{e:?}")),
            Some(Data::Cancelled) | None => Piece::Failed("cancelled".into()),
        };
        let last = !matches!(piece, Piece::Bytes(_));
        if sink.send(piece).await.is_err() || last {
            return;
        }
    }
}

/// What the page is told instead.
pub(crate) fn nothing(response: &mut Response) {
    let response = response.actual_response_mut();
    response.status = HttpStatus::new(StatusCode::NO_CONTENT, b"No Content".to_vec());
    // Asked again, the file comes again.
    response.headers = HeaderMap::new();
    response
        .headers
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    *response.body.lock() = ResponseBody::Empty;
}
