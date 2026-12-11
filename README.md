# Rust for JVM Engineers

[![ci](https://github.com/lilac/rust-for-jvm/actions/workflows/ci.yml/badge.svg)](https://github.com/lilac/rust-for-jvm/actions/workflows/ci.yml)

A short, diagram-first Rust crash course for **Java / Scala engineers**. It is not about learning to *write* Rust; it is about being able to **read the Rust that agents write, and review PRs with confidence, in 1–3 days**.

**Read it: [English](tutorial.md) · [简体中文](tutorial.zh-CN.md)**

Short on time? Read [§0, the one-page summary](tutorial.md#0-the-one-page-summary), [§3, the pointer family](tutorial.md#3-the-pointer-family-the-most-important-section) and [§12, the review checklist](tutorial.md#12-the-review-checklist-rust-written-by-agents): about 30 minutes.

## The idea

Everything that feels strange in Rust grows out of two rules:

1. Every value has exactly one owner. When the owner goes out of scope, the value is destroyed.
2. At any moment there are either any number of read-only references (`&T`) or exactly one writable reference (`&mut T`), and a reference cannot outlive its owner.

The compiler enforces both rules at compile time: no GC, yet no use-after-free, data race or null pointer. The tutorial builds on these two rules and maps every concept to something a JVM engineer already knows: the pointer family (`&`, `&mut`, `Box`, `Rc`, `Arc`, raw pointers), traits instead of overloading, auto-deref, `move`, `Option` / `Result`, closures, `Send` / `async`, and a review checklist for agent-written code.

## Every code sample is checked

Every `rust` code block is compiled and run as a doctest, and the `compile_fail` blocks (deliberate counter-examples) must really fail to compile:

```sh
cd verify
cargo test    # a recent stable Rust is enough (edition 2024 needs 1.85 or newer)
```

The same command checks that the Chinese translation keeps the structure of the English text: headings, code blocks, tables, links and section references. It does not compare prose.

## Contributing

The English version is authoritative. Edit [tutorial.md](tutorial.md) first, mirror the change into [tutorial.zh-CN.md](tutorial.zh-CN.md), then run `cargo test`. Corrections and suggestions are welcome as issues or pull requests.

## License

[MIT](LICENSE)
