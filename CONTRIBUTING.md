# Contributing to Hubio

Thank you for being here. Hubio is a young project asking a big question: what
should an operating system be when the Web is its runtime and agents live in it?
Code is one way to help. A bug report, a scenario that breaks our security, a
sharper idea or a translated page are others.

## Find something to do

- **Look at the [open issues](https://github.com/Maxanox/Hubio/issues)**, or open
  one to propose your own.
- **Translate a page of [`docs/`](docs).** Most of them are in French, and we
  want them in English. No need to compile anything.
- **Write an agent.** It takes two text files: see
  [the README](README.md#an-agent-is-two-text-files), and
  [`components/`](components) for the ones we ship.
- **Attack it.** Add a [scenario](scenarios/README.md) where an agent, tricked by
  what it reads, does something it shouldn't.
- **Try it on your machine**, and tell us what broke.

For anything large, open an issue before you write the code. It avoids building
something that goes against a choice already made, or finding out too late that
the choice deserved to change.

## Set up

Follow [Try it](README.md#try-it) in the README. You don't always need to compile
Servo, which is the slow part:

| You work on | What you need |
|---|---|
| The core, tools, models, agents | `cargo test -p hubio-core`, or the crate you change, and `cargo dev demo headless` |
| Security and agent behaviour | `cargo run -p hubio-eval`: every scenario, with a scripted model |
| The interface | `cd ui && npm ci && npm run check && npm run build && npm test`, then `cargo dev demo` to see it in Servo |
| The shell, the Web engine | `cargo dev demo`, which compiles Servo the first time |
| The OS image | `cargo dev image && cargo dev vm`, with podman and QEMU |

This repository uses Git's SHA-256 object format. You need Git 2.29 or later,
and some tools don't support it yet: if one of them fails to clone, use `git`
itself.

## The rules that hold it together

1. **Only the core acts.** An app or an agent never reaches files, the network,
   a key or Linux directly. If it needs something new, it needs a tool in the
   core, guarded by a capability.
2. **Never trust the model.** A security property has to hold even when the
   model obeys an attacker. Prove it with a test.
3. **Never say something was done when it wasn't.** This goes for agents as much
   as for error messages.
4. **Only `hubio-shell` depends on Servo**, and only `os/` knows about Fedora.
5. **People stay in control.** What an agent changes can be seen, and undone
   whenever possible.
6. **Code is in English**: names, files, interface text and new documentation.
   Older comments are still in French. Translate them as you go, if you like.

For the interface, colours and motion come from the theme's tokens, never from
hard-coded values: see [`ui/README.md`](ui/README.md).

## Send a change

1. Fork the repository, and create a branch.
2. Keep the change to one subject, with a test when it changes a behaviour.
3. Run `cargo dev check`, which does what CI does for Rust. For the interface,
   run `npm run check`, `npm run build` and `npm test` in `ui/`.
4. Open a pull request. Say what it changes for the person using Hubio, and how
   you checked it. A screenshot helps when it can be seen.

A choice that shapes the system also gets an entry in
[`docs/decisions.md`](docs/decisions.md), with its reasons.

By contributing, you agree that your work is distributed under the
[Apache-2.0](LICENSE) license.
