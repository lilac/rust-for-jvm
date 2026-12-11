# Rust Crash Course for Java / Scala Engineers

> **This English version is authoritative.** A Chinese translation is in [tutorial.zh-CN.md](tutorial.zh-CN.md). When you change this file, update the translation too (`cd verify && cargo test` fails if the structure, code blocks, tables or links drift apart).

> **Goal: in 1–3 days, be able to read the Rust that agents write and review PRs with confidence.**
> The goal is not to learn to *write* Rust: agents do that. Judging whether it is right is our job.

| Day | Read | Afterwards you can |
|---|---|---|
| Day 1 | §1–§5: Ownership · memory layout · **the pointer family** · move · borrowing and lifetimes | For any type, say who owns it, who can mutate it, and who frees it |
| Day 2 | §6–§9: **auto-deref** · **traits (method selection by type)** · enum / Result · closures and iterators | Read method chains and generic signatures |
| Day 3 | §10–§13: Concurrency / async · tooling · **the review checklist** · real code | Review a real PR |

**Only 30 minutes?** Read §0 (one page) + §3 (pointers) + §12 (review checklist).

**All code is compiled and run:** `cd verify && cargo test` (it checks the code blocks of both language versions, and that the two versions stay structurally in sync). `compile_fail` blocks are deliberate counter-examples; the tests assert that they really fail to compile. Their error codes (`E0382`, …) were checked against `rustc` one by one (stable rustdoc does not verify error codes).

**Reference setup.** The tooling and review sections assume a typical async service: tokio + tonic + serde; `unsafe` forbidden by a workspace lint; CI = `cargo fmt --check` + `clippy -D warnings` (pedantic) + `cargo test`. Adjust them to what your own project does.

---

## 0. The one-page summary

Everything that feels strange in Rust grows out of **two rules**:

1. **Every value has exactly one owner.** When the owner goes out of scope, the value is destroyed immediately (memory freed, file closed, lock released). There is no GC.
2. **Borrowing: at any moment there are either any number of read-only references `&T`, or exactly one writable reference `&mut T`; a reference cannot outlive its owner.**

The compiler enforces both rules **at compile time**. The result: no GC, yet no use-after-free, double free, data race, iterator invalidation or null pointer, and zero runtime cost.
The essence in one sentence: **aliasing and mutation cannot coexist.** Java lets you mix them freely, which is why it needs `synchronized`, `final` and defensive copies, and why `ConcurrentModificationException` exists.

**Symbols to recognize before reading any code:**

| You see | Read it as |
|---|---|
| `fn f(x: T)` | f **takes** x; you cannot use it afterwards |
| `fn f(x: &T)` | f **borrows** x read-only |
| `fn f(x: &mut T)` | f **borrows x exclusively** and may modify it |
| `Box<T>` `Vec<T>` `String` | the **exclusive owner** of heap data |
| `Arc<T>` | a **shared owner** (reference counted) |
| `'a` | a lifetime label: says that the validity of several references is related. Compile-time only; it does not exist at runtime |
| `x?` | on error, `return Err(..)`; otherwise unwrap the value |
| `T: Trait` | T must implement Trait (≈ Java `<T extends I>` / Scala context bound) |
| `impl Type { fn m(&self, ..) }` | defines methods on `Type`; `&self` ≈ `this` (read-only). No `self` = a static method (an "associated function", e.g. `Type::new(..)`). `new` is just a convention: Rust has no constructors. `Self` = the current type |
| `Option<T>` · `Result<T, E>` | no null, no exceptions: use these two (§8). `.unwrap()` = take the value, otherwise panic |
| `&'static str` | the type of a string literal (`'static` = valid for the whole program, §5.2) |

> **Review mindset:** compiling ≠ correct, but the compiler already guarantees memory safety and the absence of data races (as long as there is no `unsafe`).
> Spend your attention on **semantic correctness, panic paths, performance (clone / allocation), blocking and deadlocks, API design**. See §12.

---

## 1. Ownership and Drop

```text
Java / Scala                                Rust   (struct Person { name: String })
Person a = new Person("x");                 let a = Person::new("x");
Person b = a;                               let b = a;

 stack     heap                              stack                heap
 +---+    +----------+                       +-------------+
 | a |--->|          |                       | a (X)       |
 +---+    | Person   |                       +-------------+
 | b |--->|   "x"    |                       | b: Person   |     +-----+
 +---+    +----------+                       |   name -----|---->| "x" |
                                             +-------------+     +-----+
```

- **JVM**: a variable is a reference to a heap object; `b = a` copies the reference and both stay usable; the GC reclaims the object once nothing refers to it, at an unspecified time.
- **Rust**: `let b = a` **moves** ownership; `a` becomes invalid immediately (marked `X` in the diagram; using it is a compile error); the moment `b` goes out of scope the value is destroyed. Deterministic, no GC.

On destruction `Drop::drop` runs. This is RAII: it is as if **every variable came with its own try-with-resources**.

```rust
struct Guard(&'static str);
impl Drop for Guard {
    fn drop(&mut self) { println!("drop {}", self.0); }
}

fn main() {
    let _a = Guard("a");
    {
        let _b = Guard("b");
        println!("inner end");
    }                        // prints "drop b" here
    println!("main end");
}                            // prints "drop a" here
```

Locks, files, connections and timers are all released this way: a `MutexGuard` unlocks when it goes out of scope; a `Timer` guard reports its elapsed time on drop.

---

## 2. What values look like in memory (the basis for understanding pointers)

**Rust values are "inline" by default**: they live on the stack or directly inside another structure. An extra level of pointer must be written in the type (`&`, `Box`, `Arc`). Java is the opposite: objects almost always live on the heap, with implicit references everywhere.

```text
 s: String (24 B)                               heap
 +-----------+                              +-----+-----+-----+-----+-----+
 | ptr       |----------------------------->|  h  |  e  |  l  |  l  |  o  |
 | len = 5   |                              +-----+-----+-----+-----+-----+
 | cap = 5   |                                       ^
 +-----------+                                       |
                                                     |
 t: &str = &s[1..4]  (16 B)                          |
 +-----------+                                       |
 | ptr       |---------------------------------------+
 | len = 3   |   = "ell"
 +-----------+
```

- `String` / `Vec<T>` = 24 bytes on the stack (pointer + length + capacity) plus data on the heap; they **own** that heap memory.
- `&str` / `&[T]` = a **fat pointer** (pointer + length): just a view, owns nothing.
- A `Vec<Point>`'s elements sit **contiguously in one heap block**; a Java `ArrayList<Point>` is an array of references to objects scattered across the heap.

```rust
use std::mem::size_of;
use std::sync::Arc;

trait Shape {}
struct Point { x: i32, y: i32 }

assert_eq!(size_of::<Point>(), 8);               // inline value: just x and y, no object header
assert_eq!(size_of::<[Point; 3]>(), 24);         // an array = 3 Points back to back, no pointers
assert_eq!(size_of::<&Point>(), 8);              // a reference = one pointer
assert_eq!(size_of::<Box<Point>>(), 8);
assert_eq!(size_of::<Arc<Point>>(), 8);
assert_eq!(size_of::<&str>(), 16);               // fat pointer: ptr + len
assert_eq!(size_of::<&dyn Shape>(), 16);         // fat pointer: ptr + vtable (§7)
assert_eq!(size_of::<String>(), 24);             // ptr + len + cap
assert_eq!(size_of::<Option<Box<Point>>>(), 8);  // no null, yet Option<Box<T>> takes no extra space: None is the null pointer
```

(64-bit platform.)

---

## 3. The pointer family (the most important section)

**Every "pointer type" answers just two questions: ① who frees the target? ② how many accessors may use it at once?**

| | **Borrowed** (does not own, does not free) | **Owning** (frees the target when it goes out of scope) |
|---|---|---|
| **Exclusive** (1 accessor, writable) | `&mut T` | `Box<T>`; also `Vec<T>` `String` `HashMap` … every std collection |
| **Shared** (N accessors, read-only) | `&T` | `Rc<T>` (single thread) · `Arc<T>` (multi-thread) |
| **Unchecked** | `*const T` · `*mut T` (raw pointers; dereferencing needs `unsafe`) | — |

The rest (`MutexGuard` and so on) are combinations of these. Let's take them one by one.

### 3.1 `&T` and `&mut T`: borrowing

A pointer plus compile-time rules. It **does not own** the target and does not free it. `&T` can be copied freely; `&mut T` cannot (that is how exclusivity is guaranteed). (Compiler messages call them an "immutable borrow" and a "mutable borrow".)

```rust
fn len_of(s: &str) -> usize { s.len() }        // read-only borrow
fn shout(s: &mut String) { s.push('!'); }      // exclusive borrow, modifies

let mut s = String::from("hi");
let n = len_of(&s);        // &String is automatically converted to &str (§6)
shout(&mut s);
assert_eq!((n, s.as_str()), (2, "hi!"));
```

In Java every reference can read and write; there is no "read-only / exclusive" distinction. That is exactly what Rust sets out to eliminate.

### 3.2 `Box<T>`: the exclusive owner on the heap

Puts a value on the heap; the `Box` itself is a pointer on the stack, and the heap memory is freed when it goes out of scope. Three uses: **recursive types** (below; each `enum` variant can carry data, ≈ a Scala case class, see §8), `Box<dyn Trait>` (§7), and avoiding copies of large objects.

```rust
enum Expr {
    Num(i64),
    Add(Box<Expr>, Box<Expr>),    // without Box, Expr would have infinite size
}

fn eval(e: &Expr) -> i64 {
    match e {
        Expr::Num(n) => *n,
        Expr::Add(l, r) => eval(l) + eval(r),   // l: &Box<Expr>, automatically becomes &Expr
    }
}

let e = Expr::Add(Box::new(Expr::Num(1)), Box::new(Expr::Num(2)));
assert_eq!(eval(&e), 3);
```

Query plans, syntax trees and every other recursive data structure follow this pattern.

### 3.3 `Rc<T>` / `Arc<T>`: shared owners (reference counting)

Several owners share one piece of data; it is freed only when the **last** owner goes away. `clone()` **only copies the pointer and increments the count**; the data is untouched.
`Rc` counts non-atomically and is single-thread only; `Arc` counts atomically and can cross threads (enforced by the compiler: `Rc` is not `Send`, §10). The contents are **read-only**.
Related: `Arc<[T]>` / `Arc<str>` are shared immutable slices / strings (`Arc::from(vec)`); `Weak<T>` does not own the data and does not keep it alive; it is counted only in the weak count (`weak = 0` in the diagram below); `upgrade()` gives an `Option<Arc<T>>`; `Weak` is used to break reference cycles.

```text
let a = Arc::new(Config { .. });
let b = Arc::clone(&a);

 stack                heap
 +---+            +--------------------------+
 | a |-----+      | strong = 2 | weak = 0    |
 +---+     +----->+--------------------------+
 | b |-----+      | Config { .. }            |
 +---+            +--------------------------+
```

```rust
use std::sync::Arc;

let a = Arc::new(vec![1, 2, 3]);
let b = Arc::clone(&a);                    // copy the pointer, count +1; the Vec itself is not copied
assert_eq!(Arc::strong_count(&a), 2);
assert!(Arc::ptr_eq(&a, &b));              // both point to the same heap block
drop(b);
assert_eq!(Arc::strong_count(&a), 1);
```

- A Java reference is "shared owner + GC" by nature. In Rust, shared ownership must be written **explicitly** as `Arc`, so **seeing `Arc` tells you "several parties share this"**.
- **Review point: look at the type behind `.clone()`.** `Arc` / `Rc`: O(1), fine (often written `Arc::clone(&x)` to signal "cheap"). `Vec` / `String` / `HashMap` / large structs: **deep copy**; on a hot path, ask "can this borrow instead?"

### 3.4 Interior mutability: `Mutex` / `RwLock` / `RefCell` / `Atomic*`

The data inside an `Arc<T>` is read-only. To change it, you defer the "borrowing rules" from **compile time** to **runtime** checks:

| | Single thread | Multi-thread | On violation |
|---|---|---|---|
| Arbitrary read/write | `RefCell<T>` | `Mutex<T>` · `RwLock<T>` | `RefCell`: **panic**; `Mutex`: **blocks** (may deadlock) |
| Simple numbers | `Cell<T>` | `AtomicU64` … | — |
| Common combination | `Rc<RefCell<T>>` | **`Arc<Mutex<T>>`** · `Arc<RwLock<T>>` | |

**Read `Arc<Mutex<Vec<i32>>>` from the outside in:** shared by many → only one may mutate at a time → the data.

```text
 arc1 --+
 arc2 --+--->  [ strong=3 | Mutex{ locked | Vec{ptr,len,cap} } ]  --->  [1, 2, 3]
 arc3 --+

 m.lock() -> MutexGuard<Vec<i32>> --(DerefMut)--> &mut Vec<i32>
```

```rust
use std::sync::{Arc, Mutex};
use std::thread;

let counter = Arc::new(Mutex::new(0));
let handles: Vec<_> = (0..4)
    .map(|_| {
        let counter = Arc::clone(&counter);        // one handle per thread
        thread::spawn(move || {                    // move: transfers the handle's ownership into the thread
            for _ in 0..1000 {
                *counter.lock().unwrap() += 1;     // lock() yields a guard; *guard is the i32
            }
        })
    })
    .collect();
for h in handles {
    h.join().unwrap();
}
assert_eq!(*counter.lock().unwrap(), 4000);
```

- The `MutexGuard` returned by `lock()` is a smart pointer (it implements `Deref` / `DerefMut`) and **unlocks automatically when it goes out of scope** (RAII, §1).
- `std::sync::Mutex::lock()` returns a `Result`: if a thread panics while holding the lock, the lock is **poisoned**. Hence the ubiquitous `lock().unwrap()`; you also see `.unwrap_or_else(PoisonError::into_inner)` (ignore the poisoning and carry on: reasonable only if a panic cannot leave the protected data half-updated).
- Compared with Java: `Arc<Mutex<T>>` ≈ `synchronized (obj) { .. }`. Differences: ① in Rust the **lock and the data are bound together, so you cannot reach the data without taking the lock**; in Java, the compiler does not notice a forgotten `synchronized`. ② Rust's `Mutex` is **not reentrant**: calling `lock()` a second time on the same thread deadlocks (or panics), whereas a Java monitor allows it.

### 3.5 Raw pointers `*const T` / `*mut T`

Plain C pointers: no borrow checking, may be null, may dangle. **Creating one is safe; dereferencing needs `unsafe`.** They appear only in FFI and low-level libraries.

```rust
let x = 5;
let p = &x as *const i32;     // creating a raw pointer: safe
let y = unsafe { *p };        // dereferencing: needs unsafe. The compiler no longer guarantees p is valid
assert_eq!(y, 5);
```

A project can set the workspace lint `unsafe_code = "forbid"`: then `unsafe` **does not compile** and cannot be bypassed with `#[allow]`. So an `unsafe` in a PR, or a changed lint in `Cargo.toml`, must always be questioned.

### 3.6 One table

| Type | Owns? | Shared? | Mutable? | What `x.clone()` gives | Java analog |
|---|---|---|---|---|---|
| `&T` | no | yes | no | when `T: Clone`, calls **`T::clone`** (a deep copy for `Vec` / `String`, only a count bump for `Arc`; §6). To copy the reference itself, write `let r2 = r;` | a read-only view |
| `&mut T` | no | no | yes | same: calls `T::clone` | — (no equivalent) |
| `Box<T>` | yes | no | yes | a new `Box` holding the result of `T::clone` | a unique reference |
| `Rc<T>` | yes | yes | no | another handle, count +1 | — |
| `Arc<T>` | yes | yes | no | another handle, atomic count +1 | a plain reference |
| `Arc<Mutex<T>>` | yes | yes | yes (exclusive at runtime) | another handle, count +1 | `synchronized (obj)` |
| `*mut T` | no | — | yes | copies the pointer (raw pointers are `Copy`) | a C pointer / `Unsafe` |

> **Smart pointer** = a type that implements `Deref` (makes it "transparent", §6) and `Drop` (cleans up when it goes out of scope, §1). Most own their data (`Box` `Rc` `Arc` `String` `Vec`); a `MutexGuard` merely borrows the `Mutex` and is responsible for unlocking.

---

## 4. Move / Copy / Clone

**Assignment, argument passing and returning all "move" the value**: only the few bytes on the stack are copied, and the **source variable becomes invalid**.
Exception: `Copy` types (integers, floats, `bool`, `char`, `&T`, and tuples / arrays / `#[derive(Copy)]` structs made only of those) are copied bitwise and both copies stay usable. `Clone` is an explicit copy whose cost depends on the type (`String` deep-copies, `Arc` only bumps a count).

```text
let a = String::from("hi");

 a: [ ptr | len | cap ] -----> "hi"
          |
          |   let b = a;
          v
 a: [ X ]
 b: [ ptr | len | cap ] -----> "hi"
```

Why it is designed this way: if both a and b were valid, both would free the heap block at scope exit (a double free). Move makes "exactly one owner" provable at compile time.

```rust
let n = 5;
let m = n;                    // i32 is Copy: n is still usable
assert_eq!(n + m, 10);

let s = String::from("hi");
let t = s.clone();            // Clone: an explicit deep copy, with a cost
let u = s;                    // move: s is now invalid
assert_eq!(t, u);
```

```rust,compile_fail,E0382
let s = String::from("hi");
let u = s;
println!("{s}");              // ❌ borrow of moved value: `s`
```

### The `move` keyword (closures)

`move |..| ..` **moves every outer variable the closure uses into the closure**. The closure no longer borrows locals, so it can escape the current function (required by `thread::spawn` / `tokio::spawn`). To keep using the same `Arc` after the move, `Arc::clone` it first and move the clone (the example in §3.4).

```rust
let name = String::from("rust");
let greet = move || format!("hi {name}");     // name is moved into the closure
// println!("{name}");                        // ❌ name has been moved
assert_eq!(greet(), "hi rust");
```

### A function signature is a contract

```rust
fn consume(v: Vec<i32>) -> usize { v.len() }       // takes it: the caller cannot use v afterwards
fn read(v: &[i32]) -> i32 { v.iter().sum() }       // borrows to read
fn modify(v: &mut Vec<i32>) { v.push(0) }          // borrows to write
fn first(v: &[i32]) -> &i32 { &v[0] }              // returns a borrowed part (bound by lifetimes, §5)
```

Method receivers work the same way: `&self` reads, `&mut self` modifies, `self` consumes (it is gone afterwards, e.g. `into_iter()`, a builder's `.build()`). Java's `this` is always a "shared reference"; Rust spells it out.

### Naming conventions (guess the semantics when reading an API)

| Prefix / suffix | Meaning | Examples |
|---|---|---|
| `as_` | cheap: borrowed → borrowed (a view) | `as_str` `as_slice` |
| `to_` | expensive: borrowed → a new owned value (copy / conversion) | `to_string` `to_owned` `to_vec` |
| `into_` | consumes self, converts to something else | `into_iter` `into_bytes` |
| `_mut` | the mutable variant | `iter_mut` `get_mut` |
| `try_` | returns a `Result` | `try_from` `try_into` |

---

## 5. The borrow checker and lifetimes

### 5.1 Borrowing rules

At any moment: **any number of `&T`, or one `&mut T`, never both**. A reference is live from its creation until its **last use** (not until the end of the scope).

```rust,compile_fail,E0502
let mut v = vec![1, 2, 3];
let first = &v[0];            // the read-only borrow begins
v.push(4);                    // ❌ needs &mut v; push may reallocate, so first would dangle
println!("{first}");          // the borrow only ends here (its last use)
```

Java has no "dangling reference" (a reference points to a heap object, and growing the list does not invalidate it); the closest thing is the `ConcurrentModificationException` raised when you modify a collection while iterating it. Rust moves this whole class of problems to compile time. Fix: shorten the borrow.

```rust
let mut v = vec![1, 2, 3];
let first = v[0];             // i32 is Copy: copy the value out, the borrow ends immediately
v.push(4);
assert_eq!((first, v.len()), (1, 4));
```

### 5.2 Lifetimes `'a`: labeling how long references are valid

- `'a` is a **label**, not a type and not an object. It **does not exist at runtime**; it only tells the compiler "the validity of these references is related".
- How to read it:

```rust
fn longest<'a>(x: &'a str, y: &'a str) -> &'a str {
    if x.len() >= y.len() { x } else { y }
}
// read as: the result borrows from x or y, so it cannot outlive the shorter-lived of the two
```

- **Elision rules** (which is why 95% of code shows no `'a`): with a single input reference, the output borrows from it; with `&self`, the output borrows from `self` (not from other parameters).
- A `<'a>` on a struct (e.g. `Timer<'a>`) = "this struct cannot outlive the data it borrows". `'_` = an anonymous lifetime that the compiler infers.
- `'static` = valid for the whole program, e.g. string literals. **As a bound, `T: 'static` means "T contains no short-lived borrows", not "T lives forever".** `tokio::spawn` / `thread::spawn` require `'static`, so a spawned closure must `move` owned data (`Arc`, `String`) in rather than borrow locals:

```rust,compile_fail,E0373
let v = vec![1, 2, 3];
let h = std::thread::spawn(|| println!("{v:?}"));   // ❌ the closure borrows v, but the thread may outlive v
h.join().unwrap();                                   // fix: change || to move ||
```

```rust,compile_fail,E0515
fn upper_first(words: &[String]) -> &str {
    let up = words[0].to_uppercase();   // a String created inside the function
    &up                                 // ❌ returns a reference to a local: it is dropped when the function ends
}
```

**Review point:** a `<'a>` on a business struct, `Box::leak`, or `'static` everywhere is usually something the agent forced in to make it compile; see §12.

For the table of compile errors (and how to judge the "fixes" agents habitually apply), see **Appendix A**.

---

## 6. Auto-deref

Smart pointers (`Box` `Rc` `Arc` `String` `Vec` `MutexGuard` …) all implement the `Deref` trait, which tells the compiler "what I contain is a `Target`" (`String` → `str`, `Vec<T>` → `[T]`, `Arc<T>` → `T`). Two independent mechanisms build on it to make smart pointers "transparent":

1. **Method call `x.m()` / field access `x.f`**: the compiler tries `x` itself, then `&x`, then `&mut x`; if nothing matches it **peels one layer** along `Deref` (`*x`) and tries again, until it finds a match or runs out. The first match wins.
2. **Deref coercion** (function arguments / places with a type annotation): `&A` automatically becomes `&B` whenever `A: Deref<Target = B>`, across several layers if needed. Common ones: `&String → &str`, `&Vec<T> → &[T]`, `&Box<T> → &T`, `&Arc<T> → &T`.

For `data.lock().unwrap().push(3)` with `data: Arc<Mutex<Vec<i32>>>`, the lookup goes like this:

| Call | Candidate types, in the order tried | Outcome |
|---|---|---|
| `.lock()` | `Arc<Mutex<..>>`, then (after one deref) `Mutex<..>` | `Arc` has no `lock`; `Mutex::lock(&self)` matches, and `&` is added automatically |
| `.unwrap()` | `Result<MutexGuard<..>, ..>` | found directly on `Result`; yields a `MutexGuard<Vec<i32>>` |
| `.push(3)` | `MutexGuard<..>`, then (after one deref) `Vec<i32>` | `MutexGuard` has no `push`; `Vec::push(&mut self)` matches, and `&mut` is added automatically |

```rust
use std::rc::Rc;

let nested: Rc<Box<String>> = Rc::new(Box::new("hi".to_string()));

assert_eq!(nested.len(), 2);       // method call: auto-deref Rc → Box → String, finds String::len

fn show(s: &str) -> usize { s.len() }
assert_eq!(show(&nested), 2);      // argument passing: &Rc<Box<String>> is coerced to &str
```

**Because it tries `x` itself first, `arc.clone()` is cheap**: the first candidate type, `Arc<T>`, already has `clone`, so the lookup never reaches the `T` inside:

```rust
use std::sync::Arc;

let a = Arc::new(vec![1, 2, 3]);
let b = a.clone();            // matches clone on Arc itself: only bumps the count
let c = (*a).clone();         // explicit deref to the Vec: this is the deep copy
assert!(Arc::ptr_eq(&a, &b));
assert_eq!(Arc::strong_count(&a), 2);   // c is an independent Vec and is not counted

let v = vec![1, 2, 3];
let r = &v;
let w = r.clone();            // clone on a &Vec: yields a new Vec (a deep copy), not a copy of the reference
assert!(!std::ptr::eq(w.as_ptr(), v.as_ptr()));
```

**Calling `.clone()` on a reference `&T` (with `T: Clone`) calls `T::clone`; it does not copy the pointer**: for `Vec` / `String` that is a deep copy. Agents love to write `.clone()` on a `&T` to get around the borrow checker (§12). To copy the reference itself, simply assign `let r2 = r;` (`&T` is `Copy`).

### When you must write `*` yourself

Auto-deref happens on **method calls / field access**; deref coercion happens at **places where the target type is known** (function arguments, a typed `let`, struct fields, return values). Everywhere else you write `*` yourself:

- **Assigning through a pointer**: `*counter += 1`, `*guard = x`.
- **Comparison operators**: with `x: &i32`, `x > 2` does not compile; write `*x > 2` (arithmetic such as `&i32 * i32` has ready-made impls and works as is).
- **Iterator closure parameters**: `iter()` yields `&T`, and `filter`'s parameter adds another `&`, so you often see `|&x|`, `**x`, `*x`.

```rust,compile_fail,E0308
let v = vec![1, 2, 3];
let n = v.iter().filter(|x| x > 2).count();    // ❌ x: &&i32 cannot be compared with an integer directly
// any of these fixes: |x| **x > 2   |&&x| x > 2   or .copied() first and then |&x| x > 2 (filter always passes &Item)
```

When reading an agent's method chains, turn on your IDE's (rust-analyzer's) **inlay hints**: the real type of each step (`&&i32` or `i32`) becomes obvious. GitHub's PR diff has **no** type hints: for a complex chain, check the branch out and open it in the IDE.

---

## 7. Traits: not "overloading" but "picking the implementation by type"

Rust has **no method overloading and no inheritance**. "What this type can do" is described by a **trait**, implemented with `impl Trait for Type`; which implementation runs is decided by the **type** (at compile time), sometimes even by the **expected return type**.

| | Java overloading / overriding | Rust traits |
|---|---|---|
| Same name, different parameters | `print(int)` `print(String)`, chosen at compile time by argument types | ❌ not allowed. Use a trait + generics: the **impl is chosen by type** |
| Polymorphism | a subclass overrides; resolved at runtime by the object's actual type | generics: monomorphized at compile time; `dyn Trait`: vtable lookup at runtime |
| Adding methods to an existing type | impossible (needs a utility class / wrapper) | ✓ `impl MyTrait for String` (orphan rule: the trait or the type must be local to your crate) |
| Choosing by return type | ❌ | ✓ `parse` `collect` `into` `default` |

A trait ≈ a Java `interface` (with default methods) ≈ a Scala `trait` ≈ a **Scala type class**, all in one: `impl Describe for i32` ≈ `given Describe[Int]` (`implicit` in Scala 2), `fn show<T: Describe>` ≈ `def show[T: Describe]`. The difference: a Rust impl is **globally unique** (only one per trait + type combination) and there are no locally scoped instances, so there is no implicit ambiguity.

```rust,compile_fail,E0592
struct Printer;
impl Printer {
    fn show(&self, _x: i32) {}
    fn show(&self, _x: &str) {}     // ❌ same method name: overloading by parameter type is not supported
}
```

```rust
trait Describe {
    fn describe(&self) -> String;
}
impl Describe for i32 {
    fn describe(&self) -> String { format!("int {self}") }
}
impl Describe for String {
    fn describe(&self) -> String { format!("string {self}") }
}

fn show<T: Describe>(x: T) -> String { x.describe() }     // the impl is chosen at compile time by T's concrete type

assert_eq!(show(7), "int 7");
assert_eq!(show("a".to_string()), "string a");
```

Calling a trait method requires the trait to be **in scope** (`use`); if you see `no method named .. found`, it may simply be a missing `use`.

### 7.1 Static vs dynamic dispatch

```text
fn total<T: Shape>(xs: &[T])                fn total(xs: &[Box<dyn Shape>])

total::<Rect>     total::<Square>           Box<dyn Shape> = [ data ptr | vtable ptr ]  (16 B)
                                                                  |           |
                                                                  v           v
                                                              Rect{w,h}   [ vtable: area(), .. ]
```

```rust
trait Shape { fn area(&self) -> f64; }
struct Rect { w: f64, h: f64 }
struct Square(f64);
impl Shape for Rect   { fn area(&self) -> f64 { self.w * self.h } }
impl Shape for Square { fn area(&self) -> f64 { self.0 * self.0 } }

fn total_static<T: Shape>(xs: &[T]) -> f64 { xs.iter().map(|s| s.area()).sum() }   // homogeneous: all the same T
fn total_dyn(xs: &[Box<dyn Shape>]) -> f64 { xs.iter().map(|s| s.area()).sum() }    // heterogeneous: Rect and Square mixed

assert_eq!(total_static(&[Square(2.0), Square(3.0)]), 13.0);
let mixed: Vec<Box<dyn Shape>> = vec![Box::new(Rect { w: 1.0, h: 2.0 }), Box::new(Square(2.0))];
assert_eq!(total_dyn(&mixed), 6.0);
```

- Generics (`T: Trait` / `impl Trait`): zero cost, inlinable, bigger binary. Think C++ templates (Java generics are erased, which is different).
- `dyn Trait` (a "trait object"; `Box<dyn T>` `Arc<dyn T>` `&dyn T`): one indirect call, no inlining. Think Java interface calls. **Use it where the implementation is only known at runtime**: for example an `Arc<dyn Store>` chosen from configuration in `main` and stored; from then on only the trait is known.

### 7.2 Selecting by "return type" (what Java engineers find least familiar)

```rust
use std::collections::HashSet;

let n: i32 = "42".parse().unwrap();                 // what parse produces is decided by the type on the left
let m = "42".parse::<u8>().unwrap();                // or spell it out with ::<T> (the "turbofish")
let v: Vec<i32> = (1..4).collect();                 // which collection collect builds is decided by the type
let set: HashSet<i32> = (1..4).collect();
let s: String = "abc".into();                       // the target type of into comes from the context
let d: (i32, String, bool) = Default::default();
assert_eq!((n, m, v.len(), set.len(), s.as_str(), d.0), (42, 42, 3, 3, "abc", 0));
```

Java needs `parseInt` / `parseLong` / `parseDouble`; Rust has one generic method that looks up the `FromStr` implementation for the target type. In Scala the counterpart is implicit resolution plus return-type inference (`Factory` / `summon`).

**How to read it**: when you see `.parse()` `.collect()` `.into()` `.sum()` `Default::default()` `serde_json::from_str(..)`, **look for the type annotation** (`let x: T`, `::<T>`, the function's return type, a field type). That is what really decides the behavior.

### 7.3 The most common traits

| Trait | What it does | Java / Scala counterpart |
|---|---|---|
| `Debug` / `Display` | `{:?}` debug output / `{}` user-facing output | `toString` (split in two) |
| `Clone` / `Copy` | explicit copy (cost depends on the type) / implicit bitwise copy | `clone()` / value types |
| `PartialEq` `Eq` `Hash` | `==`, hashing | `equals` `hashCode`. `==` is **value comparison**, not reference identity |
| `PartialOrd` `Ord` | comparison, sorting | `Comparable` / `Ordering` |
| `Default` | default value | a no-arg constructor |
| `From` / `Into` / `TryFrom` | type conversion. Implementing `From` gives you `Into` for free; `?` uses it to convert error types | implicit conversions (the explicit version) |
| `Iterator` / `IntoIterator` | iteration / usable in a `for` loop | `Iterator` / `Iterable` |
| `Drop` | cleanup when leaving scope (§1) | `AutoCloseable`, but automatic |
| `Send` / `Sync` | can be moved to another thread / can be shared by reference across threads (§10) | none |
| `Serialize` / `Deserialize` | serde serialization | Jackson / circe codecs |
| `#[derive(..)]` | generates the implementations of `Debug` `Clone` `Copy` `PartialEq` `Eq` `Hash` `PartialOrd` `Ord` `Default` at compile time (and serde's two traits) | a Scala `case class` generating `equals` `toString` `copy` |

### 7.4 Reading generic signatures

```rust
use std::fmt::Debug;

fn log_all<I, T>(items: I) -> usize
where
    I: IntoIterator<Item = T>,     // I can yield T
    T: Debug,                      // T can be printed with {:?}
{
    items.into_iter().inspect(|t| println!("{t:?}")).count()
}
assert_eq!(log_all(vec![1, 2, 3]), 3);
```

`where` just moves the bounds to the end; `Item = T` is an associated type (≈ a Scala abstract type member); `impl Trait` in return position means "returns some concrete type implementing this trait; the caller doesn't care which".
An `impl Trait` in argument position is an anonymous generic: `fn f(x: impl IntoIterator<Item = u8>)` ≈ `fn f<I: IntoIterator<Item = u8>>(x: I)`. `F: Fn(A) -> Fut, Fut: Future<Output = B>` reads as "takes a function that returns a future"; at the call site you pass `|a| async move { .. }`.

---

## 8. enum / match / Option / Result / `?`

An `enum` = a "sum type" with data ≈ a Scala `sealed trait` + `case class`. A `match` **must be exhaustive**. **There is no null**: use `Option<T>`. **There are no exceptions**: use `Result<T, E>` (≈ `Either`); an unrecoverable error is a `panic!` (≈ a `RuntimeException` nobody catches: it terminates the current thread / task).

```rust
enum Query {
    Simple { table: String },
    Unary { op: String, child: Box<Query> },
    Binary { op: String, left: Box<Query>, right: Box<Query> },
}

fn depth(q: &Query) -> usize {
    match q {
        Query::Simple { .. } => 1,
        Query::Unary { child, .. } => 1 + depth(child),
        Query::Binary { left, right, .. } => 1 + depth(left).max(depth(right)),
    }
}

let leaf = |t: &str| Box::new(Query::Simple { table: t.into() });
let filtered = Box::new(Query::Unary { op: "filter".into(), child: leaf("b") });
let q = Query::Binary { op: "join".into(), left: leaf("a"), right: filtered };
assert_eq!(depth(&q), 3);
```

```scala
// the same structure in Scala
sealed trait Query
case class Simple(table: String) extends Query
case class Unary(op: String, child: Query) extends Query
case class Binary(op: String, left: Query, right: Query) extends Query
```

A `child` bound inside `match q` (where `q` is a `&Query`) is automatically a reference `&Box<Query>` (match ergonomics), and is then passed to `depth(&Query)` through §6's deref coercion.

### `?` = early return (≈ `flatMap` / for-comprehension)

```rust
use std::num::ParseIntError;

fn sum(a: &str, b: &str) -> Result<i32, ParseIntError> {
    let x: i32 = a.parse()?;       // on Err, return Err early; on Ok, take the value
    let y: i32 = b.parse()?;
    Ok(x + y)                      // the last expression (no semicolon) is the return value
}
assert_eq!(sum("1", "2"), Ok(3));
assert!(sum("1", "x").is_err());
```

`?` calls `From::from(err)` to convert the error type; that is how custom error enums are used. **A common convention: library crates define error enums with `thiserror`; only binaries use `anyhow`.**

```rust
#[derive(Debug, thiserror::Error)]
enum LoadError {
    #[error("bad number: {0}")]
    Parse(#[from] std::num::ParseIntError),    // #[from] generates From, so that ? can convert automatically
    #[error("negative: {0}")]
    Negative(i32),
}

fn load(s: &str) -> Result<i32, LoadError> {
    let n: i32 = s.parse()?;                   // ParseIntError automatically becomes LoadError::Parse
    if n < 0 { Err(LoadError::Negative(n)) } else { Ok(n) }
}
assert!(matches!(load("x"), Err(LoadError::Parse(_))));
assert!(matches!(load("-1"), Err(LoadError::Negative(-1))));
```

### Option / Result cheat sheet (it is everywhere in agent code)

| Scala `Option` / `Either` | Rust |
|---|---|
| `map(f)` | `map(f)` |
| `flatMap(f)` | `and_then(f)` |
| `getOrElse(d)` (by-name) | `unwrap_or(d)` / `unwrap_or_else(\|\| d)` (the `_else` suffix = pass a closure, evaluated lazily) |
| `orElse(o)` | `or(o)` / `or_else(\|\| o)` |
| `toRight(e)` | `ok_or(e)` / `ok_or_else(\|\| e)`: `Option` → `Result` |
| `left.map(f)` | `map_err(f)`: changes only the error type |
| `toOption` | `.ok()` (drops the error) |
| `fold(z)(f)` · `exists(p)` | `map_or(z, f)` · `is_some_and(p)` |
| `traverse` | `iter.map(f).collect::<Result<Vec<_>, _>>()?`: `Ok` only if all succeed, stops at the first `Err` |
| `get` (throws) | `unwrap()` / `expect("msg")` (panics) |

On `Result`, the closures of `unwrap_or_else` / `or_else` receive the error value (`|e| ..`); `Either.fold(fl, fr)` ≈ `map_or_else(fl, fr)`.

`as_ref()`: `Option<T>` → `Option<&T>`, borrowing the inside without moving it (often used to avoid `E0507`); `as_deref()`: `Option<String>` → `Option<&str>`. `Type::func`, enum variants and `str::len` can all be passed directly as function values to `map` / `map_err`.

```rust
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Error { Missing(String), Parse(String) }

fn port(cfg: &HashMap<String, String>) -> Result<u16, Error> {
    let raw = cfg.get("port")                                    // Option<&String>
        .ok_or_else(|| Error::Missing("port".into()))?;          // None -> Err, then ? propagates it
    raw.parse::<u16>().map_err(|e| Error::Parse(e.to_string()))  // changes only the error type; the success value passes through
}

let mut cfg = HashMap::new();
assert_eq!(port(&cfg), Err(Error::Missing("port".into())));
cfg.insert("port".to_string(), "80".to_string());
assert_eq!(port(&cfg), Ok(80));

let all: Result<Vec<i32>, _> = ["1", "2", "x"].iter().map(|s| s.parse::<i32>()).collect();
assert!(all.is_err());                                    // one failed, so the whole thing is an Err

let name: Option<String> = Some("rust".into());
assert_eq!(name.as_deref().map(str::len), Some(4));       // as_deref borrows without moving; str::len is passed to map as a function value
assert_eq!(name.as_deref(), Some("rust"));                // name is still usable
```

Other common forms: `if let Some(x) = opt { .. }`; `let Some(x) = opt else { return .. };` (let-else); `if let Some(x) = a && x > 2 { .. }` (let chains, edition 2024).

**Review point**: `unwrap()` / `expect()` are the equivalent of "throwing an unchecked exception". Fine in tests; on a request path it is a panic (§12). A `_ =>` arm in a `match` lets variants added later fall silently into the default branch; for an enum that will evolve, list every variant explicitly.

---

## 9. Closures and iterators

Much like Java Streams / Scala `Iterator` (or `.view`): **lazy**, driven by "terminal operations" such as `collect` `sum` `count` `for_each` (a `map` that nobody consumes does nothing, and the compiler warns). The only new thing is **ownership**:

| Method | Yields | Effect on the collection |
|---|---|---|
| `iter()` | `&T` | borrows; the collection survives |
| `iter_mut()` | `&mut T` | exclusive borrow; can modify in place |
| `into_iter()` | `T` | **consumes** the collection; the elements are moved out |
| `.cloned()` / `.copied()` | `&T → T` | copies the elements |

```rust
let mut v = vec![1, 2, 3];

let doubled: Vec<i32> = v.iter().map(|x| x * 2).collect();            // x: &i32 (&i32 * i32 is implemented, no need to write *x)
v.iter_mut().for_each(|x| *x += 10);                                   // x: &mut i32, writing needs an explicit *
let big: Vec<i32> = v.into_iter().filter(|&x| x > 11).collect();       // consumes v; filter's parameter is &i32, |&x| destructures it to i32
// v has been moved here and can no longer be used

assert_eq!(doubled, [2, 4, 6]);
assert_eq!(big, [12, 13]);
```

**Closures** capture variables in whatever way their use requires: read-only → borrow, modify → exclusive borrow, consume → take. `move |..| ..` forces everything to be taken (required for threads / async tasks, see §3.4 and §5.2).
Closure traits: `Fn` (captures read-only, callable many times) ⊂ `FnMut` (may modify) ⊂ `FnOnce` (may consume, callable only once). `impl Fn(i32) -> i32`, `F: FnMut(&T)` and `Box<dyn Fn(..) + Send>` in signatures all just say "takes a function like this".

---

## 10. Concurrency and async (the bulk of service code)

### 10.1 `Send` and `Sync`: data races ruled out at compile time

- **`Send`**: a value can be **moved** to another thread. **`Sync`**: a `&T` can be **shared by several threads**.
- Inferred automatically by the compiler. `Rc` and raw pointers are neither `Send` nor `Sync`; `RefCell` / `Cell` are `Send` (they can move to another thread) but not `Sync` (they cannot be shared across threads); `std`'s `MutexGuard` is not `Send`.
- A `T: Send + Sync + 'static` in a signature reads: "this T can be moved to any worker thread and does not borrow locals".

```rust,compile_fail,E0277
use std::rc::Rc;
let rc = Rc::new(5);
std::thread::spawn(move || println!("{rc}"));    // ❌ `Rc<i32>` cannot be sent between threads safely
```

### 10.2 async / await

- `async fn f() -> T` actually returns a `Future`. **A future is lazy**: calling `f()` executes nothing until it is `.await`ed (or handed to `tokio::spawn`).
  Compare: Java's `CompletableFuture` and Scala's `Future` are **eager** (they start running on creation); Scala's cats-effect `IO` / ZIO are the lazy ones.
- The standard library has no runtime; the de facto choice is **tokio**. `#[tokio::main]` / `#[tokio::test]` are macros that generate code to start the runtime.
- An `async { .. }` block is an anonymous future (≈ `IO { .. }`); `async move { .. }` moves the variables it uses into it (the `move` of §4).
- `.await` is a **suspension point**: the current task yields its thread and resumes after the I/O completes. On a multi-thread runtime it may resume on a different thread, which is why `tokio::spawn` requires the future to be `Send`, and every variable alive across an `.await` must be `Send`.
- **Dropping a future = canceling it.** For the losing branches of `select!` and timeouts, the code after the `.await` never runs.

```rust
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};   // SeqCst: the strictest memory ordering; just write it this way

static STARTED: AtomicBool = AtomicBool::new(false);

async fn work() -> u32 {
    STARTED.store(true, SeqCst);
    7
}

#[tokio::main]
async fn main() {
    let fut = work();                    // only builds a state machine; not one line of the body has run
    assert!(!STARTED.load(SeqCst));
    assert_eq!(fut.await, 7);            // .await is what drives it
    assert!(STARTED.load(SeqCst));
}
```

**The three iron rules of async** (check each one when reviewing):

1. **Do not block the thread**: `std::thread::sleep`, synchronous file / network I/O and heavy CPU work hog tokio's workers and stall other requests. Use `tokio::time::sleep` / `tokio::fs`, or `spawn_blocking` (for example, to load a model file).
2. **Do not hold a `std::sync::Mutex` guard across an `.await`**: inside `tokio::spawn` that is a compile error (the guard is not `Send`); elsewhere it may deadlock. To hold a lock across an await use `tokio::sync::Mutex`; better still, shrink the lock scope (a common pattern is to use both kinds: the std one, imported as `StdMutex`, only for short critical sections that never span an await). clippy's `await_holding_lock` also catches this.
3. **Where did the `JoinHandle` of `tokio::spawn` go?** A panic inside the task is caught by tokio: the task quietly ends and the process carries on; the default hook merely prints a line to stderr, not into tracing / metrics. If nobody awaits the handle (which yields a `JoinError`), the caller never learns that it failed.

Two more idioms: `join!(a, b)` advances several futures **within the same task** (concurrently, not in parallel across threads); in `spawn_blocking(..).await??` the first `?` unwraps the `JoinError` and the second unwraps the closure's own `Result`.

```rust,compile_fail
use std::sync::{Arc, Mutex};

let m = Arc::new(Mutex::new(0));
tokio::spawn(async move {
    let guard = m.lock().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;   // ❌ the guard lives across the .await: the future is not Send
    println!("{}", *guard);
});
```

### 10.3 Two "scary-looking" idioms

**`#[async_trait]`**: a native `async fn` in a trait **cannot** be used as a `dyn Trait`, but services often need an `Arc<dyn Store>`. `#[async_trait]` rewrites each async method to return a `Pin<Box<dyn Future + Send>>` (one extra heap allocation per call, acceptable).

```rust,compile_fail,E0038
trait Store {
    async fn get(&self, key: &str) -> Option<String>;
}
fn use_it(_s: &dyn Store) {}        // ❌ the trait is not dyn compatible, hence #[async_trait]
```

Usage: put `#[async_trait]` on the trait and on **every `impl`**.

**`Pin<Box<dyn Future<Output = T> + Send + 'a>>`**: just read it as "a boxed future". `Pin` means "do not move it again" (a future may be self-referential); no need to dig deeper. A recursive async function must be boxed at the point of recursion (`Box::pin(..)`).

---

## 11. Tooling at a glance (compared with sbt)

| Rust | JVM / sbt |
|---|---|
| **crate** (`lib.rs` / `main.rs`) | an sbt subproject / jar |
| **workspace** (`[workspace]` in the root `Cargo.toml`) | a multi-module build |
| `Cargo.toml` / `Cargo.lock` | `build.sbt` / lock file |
| `[workspace.dependencies]` + `dep.workspace = true` | centralized version management |
| `[features]` | optional dependencies + conditional compilation |
| `mod` / `use` / `pub` | package / import / public. **Private by default**; `pub(crate)` = visible inside the crate |
| `cargo fmt` / `cargo clippy` | scalafmt / scalafix + wartremover |
| `cargo deny` | dependency license / vulnerability audit |

- **Macros**: names ending in `!` (`println!` `vec!` `format!` `assert_eq!` `matches!` `info!`) and `#[..]` attributes (`#[derive]` `#[test]` `#[tokio::main]` `#[async_trait]`) expand into code at compile time. Read them like a function call / annotation; you do not need to expand them.
- **Two libraries you will see constantly**: `serde` (`#[derive(Serialize, Deserialize)]` plus attributes such as `#[serde(rename_all = "camelCase")]`, ≈ Jackson annotations / circe derivation); `tracing` (`info!(?x, %y, n = 1, "msg")` is structured logging: `?` formats with `Debug`, `%` with `Display`).
- **Expression-oriented**: `if` / `match` / `{}` all have values; **the last expression of a block without a semicolon is its value**. An extra semicolon turns it into `()`, a common source of type errors.
- **Immutable by default**: `let x` is immutable, `let mut x` is mutable; a repeated `let x = ..` **shadows** the earlier one.
- **Struct update syntax**: `Foo { a: 1, ..other }` ≈ Scala `copy`; fields you do not write are taken from `other` by ordinary assignment rules (non-`Copy` ones are moved, so `other` is only partially usable afterwards). **Global singletons**: `LazyLock::new(|| ..)` ≈ `lazy val` (initialized on first dereference); `OnceLock` is a write-once cell (`set` / `get_or_init`) whose `get()` is `None` until written.
- **Tests**: in the same file `#[cfg(test)] mod tests { use super::*; #[test] fn .. }`; the `tests/` directory holds integration tests; `#[tokio::test]` is an async test.
- A typical project: `rust-toolchain.toml` pins the toolchain, `edition = "2024"` in `Cargo.toml`, and CI runs fmt-check + clippy + test.

---

## 12. The review checklist: Rust written by agents

### 12.1 First, who has already checked what

| Guaranteed by the compiler / CI | Needs human eyes |
|---|---|
| use-after-free, double free, dangling references | **Semantic correctness** (the heart of a PR) |
| data races (`Send` / `Sync`) | **Panic paths**: `unwrap` / `expect`, indexing, division by zero, `as` truncation |
| null pointers (there is no null) | **Performance**: `clone` on hot paths, allocations, `format!`, redundant `collect` |
| forgotten errors / variants (`#[must_use]`, exhaustive `match`) | **Blocking and deadlocks**: blocking calls in async, lock scope, lock order |
| formatting, clippy pedantic, `-D warnings` | **Background tasks and cancellation**: unattended `spawn`, `select!`, unbounded queues |
| `unsafe` is forbidden (the `forbid` lint) | **API design**: `pub` scope, over-abstraction |

**Don't spend time on**: formatting, naming style, and anything clippy catches (`&Vec<T>`, redundant `return`, `.len() == 0`, …). CI blocks those.
**What CI may not cover**: check what your project's CI and clippy configuration actually enforce. Typical gaps: `cargo deny` (licenses, advisories) is often not run in CI, so run `cargo deny check` yourself for a new dependency; noisy pedantic lints such as `cast_*`, `needless_pass_by_value`, `unnecessary_wraps` and `must_use_candidate` are often set to `allow`.

### 12.2 The checklist, by priority

**Must check (correctness / stability)**

1. **`unwrap()` / `expect()` / `panic!` / indexing `v[i]` / integer division by zero in non-test code.** A panic terminates the current request or task (under tokio the process keeps running, and the caller does not know unless it awaits the `JoinHandle`). Ask for a `Result` return and `?`; for a genuine invariant use `expect("invariant: why this cannot fail")`. Integer `+ - *` overflow is the same story: it panics in debug and **silently wraps** in release; to state your intent use `checked_*` / `wrapping_*` / `saturating_*`.
2. **Swallowed errors**: `let _ = ..;`, `.ok()`, `unwrap_or_default()`, `Err(_) => {}`, an `if let Ok(..)` with no `else`. Ask at each one: "on failure, should the business behavior be fail-open, fail-closed, or alert?"
3. **`as` casts** silently truncate / wrap / saturate. Projects often `allow` clippy's `cast_*` lints, so check them by hand; prefer `try_from` / `into`:

```rust
assert_eq!(300_i32 as u8, 44);               // silent truncation (300 mod 256)
assert_eq!(-1_i32 as usize, usize::MAX);     // sign wrap-around
assert_eq!(1e20_f64 as i32, i32::MAX);       // float to integer: saturates
assert!(u8::try_from(300_i32).is_err());     // use try_from when you want a check
```

4. **Deterministic output**: the iteration order of a `HashMap` / `HashSet` **differs from run to run** (random seed). Wherever it affects output bytes (serialization, logs, parity comparisons), you must use `BTreeMap` / sorting / `IndexMap`.
5. **Shared mutable state**: for every new `Arc<Mutex<..>>` / `RwLock`, ask "do we have to share this at all?" (immutable snapshots, message passing, splitting ownership). Keep lock scopes small; take multiple locks in a consistent order; never `lock()` twice on the same thread (`Mutex` is not reentrant and will deadlock); `std` locks must not span an `.await`.
6. **RAII trap**: in `let _ = <freshly created guard>;` the `_` binds no variable, so the guard is **dropped on the spot**; write `let _guard = ..` to hold it until the end of the scope. rustc rejects this for std locks by default (`let_underscore_lock`), but **tokio locks and guards you write yourself (such as `Timer::start(..)`) are not caught**:

```rust
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

static DROPPED: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { DROPPED.store(true, SeqCst); }
}

let _ = Guard;                       // `_` binds no variable: dropped on the spot
assert!(DROPPED.load(SeqCst));
DROPPED.store(false, SeqCst);
let _guard = Guard;                  // a named binding: lives until the end of the scope
assert!(!DROPPED.load(SeqCst));
```

7. **Blocking in async / background tasks**: see the three iron rules in §10.2. Also: is the channel bounded (unbounded = no backpressure)? Do external calls have timeouts? Does the branch canceled by a `select!` leave half-finished state behind?

**Should check (performance / design)**

8. **Is this `.clone()` only there to dodge the borrow checker?** Look at the type: `Arc` / `Rc` / `Copy` → fine; `Vec` / `String` / `HashMap` / large structs, especially in loops or on the request path → ask whether it can become `&T`.
9. **Do the ownership choices in the signature make sense?** Does it take a `String` but only read it (should be `&str`)? Is the field an `Arc<T>` (shared), a `T` (exclusive) or a `&'a T` (borrowed)? Does it return a `Vec` or an `impl Iterator`?
10. **Noise signals**: `<'a>` on business structs, `Box::leak`, `'static` everywhere, a trait with a single implementation and no mocking need, generics mixed with `dyn`. Usually something the agent piled on to make it compile; ask whether it can be replaced by "owning the data".
11. **New `#[allow(..)]`**: agents like to use it to silence a warning instead of fixing it. Every one needs a reason.

**Glance over (hygiene)**

12. **Changes to `Cargo.toml`**: for a new dependency, check maintenance status, license (`cargo deny check`), whether extra `features` are enabled, and whether the version goes through `[workspace.dependencies]`; **in a workspace that sets lints centrally, a new crate must have `[lints] workspace = true`**, otherwise it escapes `unsafe_code = forbid` and the clippy configuration (cargo only prints a `missing_lints_inheritance` warning; CI usually stays green).
13. Did the behavior change come with tests? Are error paths and boundaries tested? (`unwrap` in tests is fine.)

### 12.3 One command to find risky keywords

```bash
git diff origin/master...HEAD -- '*.rs' | rg '^\+.*(\.unwrap\(\)|\.expect\(|unsafe|Box::leak|\.clone\(\)|#!?\[allow|\bas (u|i)(8|16|32|64|size)\b|Mutex|RwLock|spawn\()'
```

Test code will add noise (`unwrap` / `clone`); ignore it. Every remaining hit is a place where you may ask the agent "why?".

---

## 13. Reading real service code

Service code is assembled from a handful of recurring shapes. Learn to recognize them on sight:

| Shape | What to check in review |
|---|---|
| enum = the ADT of a sealed trait; recursion through `Box` | `Box` only where the type really is recursive; every `match` handles every variant (a catch-all `_` hides variants added later) |
| `Arc<dyn Trait>` + `#[async_trait]` | the implementation is chosen once, in `main`, from configuration; `#[async_trait]` is on the trait **and** on every `impl` |
| RAII + a struct with a lifetime | a guard such as `Timer<'a>` borrows what it reports to and does its work in `Drop` |
| recursive async + `Pin<Box<dyn Future>>` | the recursive call is boxed; the `Send` and `'a` bounds are in the signature |
| `spawn_blocking` | blocking or CPU-heavy work (for example loading a model file) is moved off the async workers |
| `thiserror` (libraries) / `anyhow` (binaries) | libraries return their own error enum; only `main` and glue code use `anyhow` |

**Exercise 1: read a signature**

```rust
use std::{future::Future, pin::Pin, sync::Arc};

enum Expr {
    Num(i64),
    Add(Box<Expr>, Box<Expr>),
}

struct Engine;

impl Engine {
    fn eval<'a>(
        self: &'a Arc<Self>,
        e: &'a Expr,
    ) -> Pin<Box<dyn Future<Output = i64> + Send + 'a>> {
        Box::pin(async move {
            match e {
                Expr::Num(n) => *n,
                Expr::Add(l, r) => self.eval(l).await + self.eval(r).await,
            }
        })
    }
}

#[tokio::main]
async fn main() {
    let engine = Arc::new(Engine);
    let e = Expr::Add(Box::new(Expr::Num(1)), Box::new(Expr::Num(2)));
    assert_eq!(engine.eval(&e).await, 3);
}
```

> `self` is an `&Arc<Engine>`: the method must be called through an `Arc` (`engine.eval(&e)` borrows it automatically), and when needed `Arc::clone(self)` hands shared ownership to a child task. `e` borrows the expression tree. It returns a boxed future: `Send` means it can cross threads, `'a` means it borrows `self` and `e` and cannot outlive them. It is boxed because `eval` is **recursive**: the compiler cannot size the future of an `async fn` that awaits itself, so the recursive call has to go through a `Box`.

**Exercise 2: read a type alias and its use**

```rust
use std::{collections::HashMap, sync::Arc};

use futures::future::{BoxFuture, FutureExt, Shared, TryFutureExt};
use tokio::sync::Mutex;

#[derive(Debug)]
struct LoadError;                                        // deliberately not `Clone`

type SharedResult = Shared<BoxFuture<'static, Result<u64, Arc<LoadError>>>>;

struct Cache {
    inflight: Mutex<HashMap<String, SharedResult>>,      // tokio::sync::Mutex
}

impl Cache {
    async fn get(&self, key: String) -> Result<u64, Arc<LoadError>> {
        let fut = {
            let mut map = self.inflight.lock().await;
            map.entry(key.clone())
                .or_insert_with(|| load(key).map_err(Arc::new).boxed().shared())
                .clone()
        };                                               // ← the guard is dropped here
        fut.await
    }
}

async fn load(key: String) -> Result<u64, LoadError> {
    if key.is_empty() { Err(LoadError) } else { Ok(key.len() as u64) }
}

#[tokio::main]
async fn main() {
    let cache = Cache { inflight: Mutex::new(HashMap::new()) };
    assert_eq!(cache.get("abc".into()).await.unwrap(), 3);
}
```

> A **de-duplicating cache**: the first request to arrive wraps the work in a `Shared` future and puts it in the map; later requests with the same key `.clone()` the handle and await **the same computation**, so the work runs only once. `Shared` requires the output to be `Clone`, hence the error is wrapped as `Arc<LoadError>` (`map_err(Arc::new)`).
> The lock is held only for the instant of looking up / inserting; **it is already released while the result is awaited**, a positive example of "don't hold a lock across an await".
> A review question: when is an entry ever removed? Here, never. That is fine for an exercise, but in a long-running service it is an unbounded cache.

---

## 14. Learning path and resources

**Day 1 (about 3 hours)**: read §1–§5. In the [Rust Playground](https://play.rust-lang.org), **fix every `compile_fail` block of this document until it compiles**, then deliberately break the ones that compile. **Reading compiler errors closely is the fastest way to learn**; Rust's errors are famously detailed and often suggest the fix.
**Day 2 (about 3 hours)**: read §6–§9 and do the move_semantics, structs, enums, traits, iterators and smart_pointers groups of [Rustlings](https://github.com/rust-lang/rustlings).
**Day 3 (about 3 hours)**: read §10–§13. Pick a merged PR from a Rust project you work on (or any busy open-source Rust repository), walk through a review with the §12 checklist, and run the project's CI checks locally.

**Tools**: VS Code + rust-analyzer (or RustRover), with **inlay hints turned on**; `cargo expand` to see macro expansions; `cargo doc --open` for the docs of your dependencies; `cargo tree` for the dependency tree.

**Resources**

- [The Rust Programming Language](https://doc.rust-lang.org/book/): the chapters on Ownership, Generic Types / Traits / Lifetimes, Smart Pointers, Fearless Concurrency and Async
- [Comprehensive Rust](https://google.github.io/comprehensive-rust/) (by Google; free, organized by day, good for learning as a team)
- [Tokio tutorial](https://tokio.rs/tokio/tutorial)
- [Clippy lints](https://rust-lang.github.io/rust-clippy/master/) (when reviewing, look up "why does this lint exist")
- Jon Gjengset's "Crust of Rust" video series (lifetimes, smart pointers, channels, …)

---

## Appendix A: Compile errors at a glance (and how to judge the "fixes" agents habitually apply)

| Error | Meaning | What agents typically do | Ask in review |
|---|---|---|---|
| **E0382** use of moved value | the value has been moved | `.clone()` / switch to a borrow / switch to `Arc` | What type is being cloned? Is it expensive? Could `&` be passed? |
| **E0502** / **E0499** | `&` conflicts with `&mut` / two `&mut` | shorten the borrow / clone first / split fields / collect first, then mutate | Did the logic change? (e.g. it now uses a stale snapshot) |
| **E0505** | a value is moved while borrowed | reorder / clone | same as above |
| **E0597** / **E0515** | a reference outlives its data / returns a reference to a local | return an owned type (`String`) / `Arc` / `Box::leak` | `leak` = a memory leak; does the owned type add an allocation on a hot path? |
| **E0373** | a closure borrows a local but must cross a thread / task | `move` + `Arc::clone` first | Is what gets moved in an `Arc` or a big chunk of data? |
| **E0277** `Rc` cannot be sent; and the error that has no code, `future cannot be sent between threads safely` | a non-thread-safe type crossing threads / an `.await` | `Rc→Arc`, `RefCell→Mutex`, shrink the lock scope | Is a lock held across an await? |
| **E0507** cannot move out of borrow | trying to move a field out of a `&T` | `.clone()` / `mem::take` / `Option::take` | After the `take`, is the state left behind (default / None) reasonable? |
| **E0106** missing lifetime specifier | returns a reference but the compiler can't tell what it borrows from | add `'a` / return an owned type | Was yet another `<'a>` added to a struct? |
| **E0308** mismatched types | a type mismatch (`&&i32` vs `i32` is the most common) | add `*` / `&` / `.copied()` | — |
| **E0599** no method named .. | the method doesn't exist / the trait isn't `use`d | add a `use` | — |
| **E0038** not dyn compatible | the trait cannot be used as `dyn` | `#[async_trait]` / switch to generics | Is dynamic dispatch really needed? |
