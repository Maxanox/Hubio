//! Les apps qui flottent (picture-in-picture), dessinées avec des coins
//! arrondis et une ombre.
//!
//! Servo recopie le tampon d'une WebView dans la fenêtre par un simple
//! `glBlitFramebuffer` : un rectangle opaque, sans transparence ni masque.
//! Pour arrondir les coins d'une app qui flotte, le shell compose lui-même
//! sa fenêtre, avec un petit shader :
//!
//! 1. après la copie de l'accueil, il garde le cadre que l'accueil dessine à
//!    l'endroit de l'app (barre de titre, bord, poignée) ;
//! 2. après la copie de l'app du premier plan, pour chaque app qui flotte
//!    (de la plus basse à la plus haute), il garde ce qu'il y a dessous, y
//!    recopie l'app (le blit de Servo), garde l'app, puis dessine un seul
//!    rectangle qui mélange le tout : le dessous assombri par l'ombre, le
//!    cadre, l'app dans le cadre, et des coins arrondis lissés.
//!
//! Les copies sont de petites zones (la fenêtre flottante et son ombre),
//! faites par le GPU (`glCopyTexImage2D`).
//!
//! WebRender tourne dans le même contexte OpenGL et garde en mémoire l'état
//! qu'il croit lié : tout ce que ce module change (programme, VAO, textures,
//! zone d'affichage) est remis comme avant.

// Les appels OpenGL de glow sont tous `unsafe` : ce module en a besoin, et
// seulement lui (le crate garde `deny`).
#![allow(unsafe_code)]

use glow::HasContext as _;

/// Un rectangle en coordonnées OpenGL de la fenêtre (origine en bas à
/// gauche), en pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl GlRect {
    /// Out of every window: a floating window that is all frame.
    pub const NOWHERE: Self = Self {
        x: -10,
        y: -10,
        width: 1,
        height: 1,
    };

    /// Ce rectangle borné à la fenêtre ; `None` s'il en sort.
    pub fn clamp(self, window_w: i32, window_h: i32) -> Option<Self> {
        let x0 = self.x.max(0);
        let y0 = self.y.max(0);
        let x1 = (self.x + self.width).min(window_w);
        let y1 = (self.y + self.height).min(window_h);
        (x1 > x0 && y1 > y0).then_some(Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }

    pub fn grow(self, by: i32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2 * by,
            height: self.height + 2 * by,
        }
    }

    fn uniform(self) -> [f32; 4] {
        [
            self.x as f32,
            self.y as f32,
            self.width.max(1) as f32,
            self.height.max(1) as f32,
        ]
    }
}

/// Une fenêtre flottante à dessiner, en coordonnées OpenGL.
#[derive(Debug, Clone, Copy)]
pub struct Floating {
    /// Le cadre entier (barre de titre comprise).
    pub frame: GlRect,
    /// La zone de l'app dans le cadre.
    pub content: GlRect,
    pub radius: f32,
    /// Le côté du carré de la poignée (en bas à droite), laissé à l'accueil.
    pub grip: f32,
    /// De combien tout le reste de la fenêtre est assombri derrière elle
    /// (0 : seulement son ombre). Pour la feuille d'une visite.
    pub dim: f32,
    /// How dark its shadow is, at the edge (0 to 1).
    pub shade: f32,
}

/// La fenêtre où l'on dessine : son tampon, sa taille en pixels et sa
/// densité (pour l'ombre).
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub framebuffer: Option<glow::NativeFramebuffer>,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

/// La place laissée autour du cadre pour l'ombre.
const SHADOW_MARGIN: i32 = 40;

const VERTEX: &str = r#"
uniform vec4 u_region;
uniform vec2 u_window;
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 px = u_region.xy + corner * u_region.zw;
    gl_Position = vec4(px / u_window * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const FRAGMENT: &str = r#"
uniform sampler2D u_under;
uniform sampler2D u_frame;
uniform sampler2D u_content;
uniform vec4 u_under_rect;
uniform vec4 u_frame_rect;
uniform vec4 u_content_rect;
uniform vec4 u_window_frame;
uniform float u_radius;
uniform float u_grip;
uniform float u_scale;
uniform float u_dim;
uniform float u_shade;
out vec4 color;

// Distance signée à un rectangle aux coins arrondis.
float rounded_box(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec3 sample_in(sampler2D t, vec4 rect, vec2 p) {
    return texture(t, (p - rect.xy) / rect.zw).rgb;
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 half_size = u_window_frame.zw * 0.5;
    vec2 center = u_window_frame.xy + half_size;
    float d = rounded_box(p - center, half_size, u_radius);
    // L'ombre : un peu plus bas que la fenêtre, douce.
    float ds = rounded_box(p - center + vec2(0.0, 10.0 * u_scale), half_size, u_radius);
    float shadow = u_shade * (1.0 - smoothstep(-8.0 * u_scale, 30.0 * u_scale, ds));
    vec3 under = sample_in(u_under, u_under_rect, p) * (1.0 - max(shadow, u_dim));
    vec4 c = u_content_rect;
    bool in_content = p.x >= c.x && p.y >= c.y && p.x < c.x + c.z && p.y < c.y + c.w;
    bool in_grip = p.x >= u_window_frame.x + u_window_frame.z - u_grip
        && p.y < u_window_frame.y + u_grip;
    vec3 window = (in_content && !in_grip)
        ? sample_in(u_content, u_content_rect, p)
        : sample_in(u_frame, u_frame_rect, p);
    float inside = clamp(0.5 - d, 0.0, 1.0);
    color = vec4(mix(under, window, inside), 1.0);
}
"#;

/// Ce que le peintre garde d'une image à l'autre : son programme et ses
/// textures.
pub struct FloatPainter {
    program: glow::NativeProgram,
    vao: glow::NativeVertexArray,
    under: glow::NativeTexture,
    content: glow::NativeTexture,
    /// Le cadre de chaque fenêtre flottante, gardé après la copie de
    /// l'accueil, et la zone copiée.
    frames: Vec<(glow::NativeTexture, Option<GlRect>)>,
}

/// L'état OpenGL que le peintre change, pour le remettre ensuite.
struct Saved {
    program: Option<glow::NativeProgram>,
    vao: Option<glow::NativeVertexArray>,
    active: i32,
    textures: [Option<glow::NativeTexture>; 3],
    viewport: [i32; 4],
    blend: bool,
    scissor: bool,
    depth: bool,
}

impl FloatPainter {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let header = if gl.version().is_embedded {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 150\n"
        };
        unsafe {
            let program = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, FRAGMENT),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{header}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let log = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    gl.delete_program(program);
                    return Err(format!("shader: {log}"));
                }
                gl.attach_shader(program, shader);
                shaders.push(shader);
            }
            gl.link_program(program);
            for shader in shaders {
                gl.detach_shader(program, shader);
                gl.delete_shader(shader);
            }
            if !gl.get_program_link_status(program) {
                let log = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(format!("program: {log}"));
            }
            let vao = gl.create_vertex_array()?;
            let saved = Saved::take(gl);
            let under = new_texture(gl)?;
            let content = new_texture(gl)?;
            saved.restore(gl);
            Ok(Self {
                program,
                vao,
                under,
                content,
                frames: Vec::new(),
            })
        }
    }

    /// Juste après la copie de l'accueil : garde le cadre que l'accueil
    /// dessine pour chaque fenêtre flottante.
    pub fn capture_frames(&mut self, gl: &glow::Context, to: Target, floating: &[Floating]) {
        let (target, window) = (to.framebuffer, (to.width, to.height));
        unsafe {
            let saved = Saved::take(gl);
            while self.frames.len() < floating.len() {
                match new_texture(gl) {
                    Ok(t) => self.frames.push((t, None)),
                    Err(e) => {
                        eprintln!("hubio-shell: floating window texture: {e}");
                        break;
                    }
                }
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, target);
            gl.active_texture(glow::TEXTURE0);
            for (f, (texture, copied)) in floating.iter().zip(self.frames.iter_mut()) {
                *copied = f.frame.clamp(window.0, window.1);
                if let Some(r) = copied {
                    copy(gl, *texture, *r);
                }
            }
            saved.restore(gl);
        }
    }

    /// Dessine la fenêtre flottante `index` : `blit` y recopie l'app (le
    /// blit de Servo), le reste est composé ici.
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        to: Target,
        index: usize,
        f: &Floating,
        blit: impl FnOnce(),
    ) {
        let (target, window, scale) = (to.framebuffer, (to.width, to.height), to.scale);
        let Some((frame_texture, Some(frame_rect))) = self.frames.get(index).copied() else {
            blit();
            return;
        };
        // Ce qui est redessiné : la fenêtre et son ombre, ou tout l'écran
        // s'il est assombri derrière elle.
        let region = if f.dim > 0.0 {
            GlRect {
                x: 0,
                y: 0,
                width: window.0,
                height: window.1,
            }
        } else {
            f.frame.grow(SHADOW_MARGIN)
        };
        let Some(region) = region.clamp(window.0, window.1) else {
            return;
        };
        unsafe {
            let saved = Saved::take(gl);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            gl.active_texture(glow::TEXTURE0);
            copy(gl, self.under, region);
            saved.restore(gl);
        }
        blit();
        // None for what the home page draws alone (a menu, a dialog).
        let content_rect = f.content.clamp(window.0, window.1);
        unsafe {
            let saved = Saved::take(gl);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            gl.active_texture(glow::TEXTURE0);
            if let Some(r) = content_rect {
                copy(gl, self.content, r);
            }

            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.viewport(0, 0, window.0, window.1);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            let p = self.program;
            let set4 = |name: &str, v: [f32; 4]| {
                let l = gl.get_uniform_location(p, name);
                gl.uniform_4_f32(l.as_ref(), v[0], v[1], v[2], v[3]);
            };
            set4("u_region", region.uniform());
            set4("u_under_rect", region.uniform());
            set4("u_frame_rect", frame_rect.uniform());
            set4(
                "u_content_rect",
                content_rect.map_or([0.0; 4], GlRect::uniform),
            );
            set4("u_window_frame", f.frame.uniform());
            let set1 = |name: &str, v: f32| {
                let l = gl.get_uniform_location(p, name);
                gl.uniform_1_f32(l.as_ref(), v);
            };
            set1("u_radius", f.radius);
            set1("u_grip", f.grip);
            set1("u_scale", scale);
            set1("u_shade", f.shade);
            set1("u_dim", f.dim.clamp(0.0, 1.0));
            set1("u_shade", f.shade.clamp(0.0, 1.0));
            let l = gl.get_uniform_location(p, "u_window");
            gl.uniform_2_f32(l.as_ref(), window.0 as f32, window.1 as f32);
            for (unit, (name, texture)) in [
                ("u_under", self.under),
                ("u_frame", frame_texture),
                ("u_content", self.content),
            ]
            .into_iter()
            .enumerate()
            {
                gl.active_texture(glow::TEXTURE0 + unit as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                let l = gl.get_uniform_location(p, name);
                gl.uniform_1_i32(l.as_ref(), unit as i32);
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            saved.restore(gl);
        }
    }
}

/// Le tampon où l'on dessine en ce moment (celui de la fenêtre, après
/// `prepare_for_rendering`).
pub fn bound_framebuffer(gl: &glow::Context) -> Option<glow::NativeFramebuffer> {
    unsafe { gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) }
}

/// Une texture vide, lue au pixel près, sans répétition.
unsafe fn new_texture(gl: &glow::Context) -> Result<glow::NativeTexture, String> {
    unsafe {
        let texture = gl.create_texture()?;
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
            (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        Ok(texture)
    }
}

/// Copie la zone `r` du tampon lu dans `texture` (unité 0).
unsafe fn copy(gl: &glow::Context, texture: glow::NativeTexture, r: GlRect) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        // RGB : toujours compatible avec le tampon de la fenêtre (en GLES,
        // la texture ne peut pas avoir plus de composantes que lui).
        gl.copy_tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGB,
            r.x,
            r.y,
            r.width,
            r.height,
            0,
        );
    }
}

impl Saved {
    unsafe fn take(gl: &glow::Context) -> Self {
        unsafe {
            let active = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
            let mut textures = [None; 3];
            for (i, t) in textures.iter_mut().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                *t = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
            }
            gl.active_texture(active as u32);
            let mut viewport = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            Self {
                program: gl.get_parameter_program(glow::CURRENT_PROGRAM),
                vao: gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING),
                active,
                textures,
                viewport,
                blend: gl.is_enabled(glow::BLEND),
                scissor: gl.is_enabled(glow::SCISSOR_TEST),
                depth: gl.is_enabled(glow::DEPTH_TEST),
            }
        }
    }

    unsafe fn restore(&self, gl: &glow::Context) {
        unsafe {
            for (i, t) in self.textures.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, *t);
            }
            gl.active_texture(self.active as u32);
            gl.use_program(self.program);
            gl.bind_vertex_array(self.vao);
            let [x, y, w, h] = self.viewport;
            gl.viewport(x, y, w, h);
            for (cap, on) in [
                (glow::BLEND, self.blend),
                (glow::SCISSOR_TEST, self.scissor),
                (glow::DEPTH_TEST, self.depth),
            ] {
                if on {
                    gl.enable(cap);
                } else {
                    gl.disable(cap);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_are_clamped_to_the_window() {
        let r = GlRect {
            x: -10,
            y: 5,
            width: 50,
            height: 20,
        };
        assert_eq!(
            r.clamp(30, 100),
            Some(GlRect {
                x: 0,
                y: 5,
                width: 30,
                height: 20
            })
        );
        assert_eq!(r.clamp(100, 4), None);
        assert_eq!(r.grow(2).width, 54);
    }
}

/// A part of the window kept aside and put back: the home page drawn over
/// the app in front (a Web tab's sidebar over the page in focus mode). The
/// region is copied after the home page is drawn, and copied back after the
/// app (Servo's blit always fills its whole target, it cannot be clipped).
pub struct KeptRegion {
    framebuffer: glow::NativeFramebuffer,
    texture: glow::NativeTexture,
    size: (i32, i32),
}

impl KeptRegion {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let bound = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
            let texture = new_texture(gl)?;
            gl.bind_texture(glow::TEXTURE_2D, bound);
            let framebuffer = gl.create_framebuffer()?;
            Ok(Self {
                framebuffer,
                texture,
                size: (0, 0),
            })
        }
    }

    /// Copies the region `r` of the window (GL coordinates) aside.
    pub fn capture(&mut self, gl: &glow::Context, to: Target, r: GlRect) {
        unsafe {
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            gl.disable(glow::SCISSOR_TEST);
            if self.size != (r.width, r.height) {
                let bound = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    r.width,
                    r.height,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(self.texture),
                    0,
                );
                gl.bind_texture(glow::TEXTURE_2D, bound);
                let complete =
                    gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
                gl.bind_framebuffer(glow::FRAMEBUFFER, to.framebuffer);
                if !complete {
                    eprintln!("hubio-shell: overlay region: framebuffer incomplete");
                    self.size = (0, 0);
                    if scissor {
                        gl.enable(glow::SCISSOR_TEST);
                    }
                    return;
                }
                self.size = (r.width, r.height);
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, to.framebuffer);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.framebuffer));
            gl.blit_framebuffer(
                r.x,
                r.y,
                r.x + r.width,
                r.y + r.height,
                0,
                0,
                r.width,
                r.height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, to.framebuffer);
            if scissor {
                gl.enable(glow::SCISSOR_TEST);
            }
        }
    }

    /// Puts the region kept by `capture` back at `r`.
    pub fn restore(&self, gl: &glow::Context, to: Target, r: GlRect) {
        if self.size != (r.width, r.height) {
            return;
        }
        unsafe {
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.framebuffer));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, to.framebuffer);
            gl.blit_framebuffer(
                0,
                0,
                r.width,
                r.height,
                r.x,
                r.y,
                r.x + r.width,
                r.y + r.height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, to.framebuffer);
            if scissor {
                gl.enable(glow::SCISSOR_TEST);
            }
        }
    }
}
