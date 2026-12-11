# Rust 速成：写给 Java / Scala 工程师

> **以英文版为准**：本文是[英文版](tutorial.md)的中文翻译，两者不一致时以英文版为准。修改时请先改英文版，再同步本文（章节结构、代码块、表格或链接不一致时，`cd verify && cargo test` 会失败）。

> **目标：在 1–3 天内，能够读懂智能体编写的 Rust 代码，并有把握地审核 PR。**
> 目标不是学会*编写* Rust，这是智能体的工作；判断它写得对不对，才是我们的职责。

| 日程 | 阅读内容 | 学完之后你可以 |
|---|---|---|
| 第 1 天 | §1–§5：所有权 · 内存布局 · **指针家族** · 移动 · 借用与生命周期 | 对任意类型，说清它归谁所有、谁能修改、由谁释放 |
| 第 2 天 | §6–§9：**自动解引用** · **trait（按类型选择方法）** · 枚举与 `Result` · 闭包与迭代器 | 读懂方法调用链和泛型签名 |
| 第 3 天 | §10–§13：并发与异步 · 工具链 · **审核清单** · 真实代码 | 审核一个真实的 PR |

**只有 30 分钟？** 请阅读 §0（一页纸总结）、§3（指针）和 §12（审核清单）。

**所有代码都经过编译和运行验证**：`cd verify && cargo test`（它会检查两个语言版本中的代码块，并检查两个版本的结构是否保持同步）。标注为 `compile_fail` 的代码块是有意写错的反例，测试会断言它们确实无法通过编译；其中的错误码（如 `E0382`）已逐一用 `rustc` 核对过（稳定版 rustdoc 本身不校验错误码）。

**参考配置**：工具链与审核相关的章节以一个典型的异步服务为前提：tokio + tonic + serde；`unsafe` 被工作空间级别的静态检查禁止；持续集成（CI）= `cargo fmt --check` + `clippy -D warnings`（`pedantic` 级别）+ `cargo test`。如果你的项目与此不同，请相应调整。

---

## 0. 一页纸总结

Rust 中所有“反直觉”的地方，都源于**两条规则**：

1. **每个值有且只有一个所有者。** 所有者离开作用域时，值立即被销毁（释放内存、关闭文件、释放锁）。没有垃圾回收。
2. **借用：任一时刻，要么存在任意多个只读引用 `&T`，要么只存在一个可写引用 `&mut T`；引用不能比它的所有者活得更久。**

编译器在**编译期**强制执行这两条规则。结果是：没有垃圾回收，却不会出现释放后使用、重复释放、数据竞争、迭代器失效和空指针，同时没有运行期开销。
一句话概括：**别名（多个引用指向同一份数据）与可变性不能同时存在。** Java 允许两者随意混用，因此才需要 `synchronized`、`final` 和防御性拷贝，也才有 `ConcurrentModificationException`。

**阅读代码之前需要认识的符号：**

| 看到 | 读作 |
|---|---|
| `fn f(x: T)` | `f` **取得** `x` 的所有权，调用之后你不能再使用 `x` |
| `fn f(x: &T)` | `f` **只读借用** `x` |
| `fn f(x: &mut T)` | `f` **独占借用** `x`，并可能修改它 |
| `Box<T>` `Vec<T>` `String` | 堆上数据的**独占所有者** |
| `Arc<T>` | **共享所有者**（引用计数） |
| `'a` | 生命周期标注：表示若干引用的有效期相互关联。只存在于编译期，运行期不存在 |
| `x?` | 出错时 `return Err(..)`，否则取出其中的值 |
| `T: Trait` | `T` 必须实现 `Trait`（≈ Java 的 `<T extends I>` / Scala 的上下文界定） |
| `impl Type { fn m(&self, ..) }` | 为 `Type` 定义方法；`&self` ≈ `this`（只读）。没有 `self` 的是静态方法（称为“关联函数”，如 `Type::new(..)`）。`new` 只是一种命名约定：Rust 没有构造函数。`Self` 表示当前类型 |
| `Option<T>` · `Result<T, E>` | 没有 `null`，也没有异常，用这两个类型代替（§8）。`.unwrap()` 表示取出值，失败则 panic |
| `&'static str` | 字符串字面量的类型（`'static` 表示在整个程序运行期间有效，§5.2） |

> **审核思路**：能通过编译不等于正确，但编译器已经保证了内存安全，并排除了数据竞争（前提是没有 `unsafe`）。
> 应把注意力放在**语义是否正确、panic 路径、性能（克隆与内存分配）、阻塞与死锁、API 设计**上。见 §12。

---

## 1. 所有权与 `Drop`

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

- **JVM**：变量是指向堆对象的引用；`b = a` 复制的是引用，两个变量都仍然可用；当没有任何引用指向该对象时，由垃圾回收器在不确定的时间回收它。
- **Rust**：`let b = a` 把所有权**移动**到了 `b`；`a` 立即失效（图中标记为 `X`；再使用它会导致编译错误）；`b` 离开作用域的那一刻，值就被销毁。这个过程是确定的，没有垃圾回收。

值被销毁时会调用 `Drop::drop`。这就是 RAII（资源获取即初始化）：相当于**每个变量都自带一个 `try-with-resources`**。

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
    }                        // 在这里输出 "drop b"
    println!("main end");
}                            // 在这里输出 "drop a"
```

锁、文件、连接和计时器都是这样释放的：`MutexGuard` 离开作用域时自动解锁；`Timer` 守卫在被销毁时上报耗时。

---

## 2. 值在内存中的样子（理解指针的前提）

**Rust 的值默认是“内联”的**：它们位于栈上，或直接嵌在另一个结构体内部。要多一层指针，必须在类型中写明（`&`、`Box`、`Arc`）。Java 则正好相反：对象几乎都在堆上，随处都是隐式引用。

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

- `String` / `Vec<T>` = 栈上 24 字节（指针 + 长度 + 容量），外加堆上的数据；它们**拥有**这块堆内存。
- `&str` / `&[T]` = **胖指针**（指针 + 长度）：只是一个视图，不拥有数据。
- `Vec<Point>` 的元素**连续存放在同一块堆内存中**；而 Java 的 `ArrayList<Point>` 是一个引用数组，指向散落在堆各处的对象。

```rust
use std::mem::size_of;
use std::sync::Arc;

trait Shape {}
struct Point { x: i32, y: i32 }

assert_eq!(size_of::<Point>(), 8);               // 内联的值：就是 x 和 y 本身，没有对象头
assert_eq!(size_of::<[Point; 3]>(), 24);         // 数组 = 3 个 Point 紧挨着存放，没有指针
assert_eq!(size_of::<&Point>(), 8);              // 引用 = 一个指针
assert_eq!(size_of::<Box<Point>>(), 8);
assert_eq!(size_of::<Arc<Point>>(), 8);
assert_eq!(size_of::<&str>(), 16);               // 胖指针：指针 + 长度
assert_eq!(size_of::<&dyn Shape>(), 16);         // 胖指针：指针 + 虚表（§7）
assert_eq!(size_of::<String>(), 24);             // 指针 + 长度 + 容量
assert_eq!(size_of::<Option<Box<Point>>>(), 8);  // 没有 null，但 Option<Box<T>> 不占额外空间：None 就是空指针
```

（以上为 64 位平台。）

---

## 3. 指针家族（最重要的一节）

**每一种“指针类型”只回答两个问题：① 谁负责释放目标？② 同一时刻允许几个使用方访问它？**

| | **借用**（不拥有，也不负责释放） | **拥有**（离开作用域时释放目标） |
|---|---|---|
| **独占**（1 个使用方，可写） | `&mut T` | `Box<T>`；还有 `Vec<T>`、`String`、`HashMap` 等所有标准库集合 |
| **共享**（N 个使用方，只读） | `&T` | `Rc<T>`（单线程）· `Arc<T>`（多线程） |
| **不受检查** | `*const T` · `*mut T`（裸指针，解引用需要 `unsafe`） | — |

其余类型（如 `MutexGuard`）都是这几种的组合。下面逐个介绍。

### 3.1 `&T` 与 `&mut T`：借用

指针加上编译期规则。它**不拥有**目标，也不负责释放。`&T` 可以随意复制；`&mut T` 不能复制（以此保证独占）。（编译器的错误信息里把它们分别称为 `immutable borrow` 和 `mutable borrow`。）

```rust
fn len_of(s: &str) -> usize { s.len() }        // 只读借用
fn shout(s: &mut String) { s.push('!'); }      // 独占借用，会修改内容

let mut s = String::from("hi");
let n = len_of(&s);        // &String 自动转换为 &str（§6）
shout(&mut s);
assert_eq!((n, s.as_str()), (2, "hi!"));
```

在 Java 中，所有引用都既能读也能写，没有“只读 / 独占”之分，而这正是 Rust 要消除的问题。

### 3.2 `Box<T>`：堆上的独占所有者

把值放到堆上；`Box` 本身是栈上的一个指针，离开作用域时堆内存随之释放。主要有三种用途：**递归类型**（见下例；`enum` 的每个变体都可以携带数据，≈ Scala 的样例类，参见 §8）、`Box<dyn Trait>`（§7），以及避免复制大对象。

```rust
enum Expr {
    Num(i64),
    Add(Box<Expr>, Box<Expr>),    // 没有 Box 的话，Expr 的大小将是无限的
}

fn eval(e: &Expr) -> i64 {
    match e {
        Expr::Num(n) => *n,
        Expr::Add(l, r) => eval(l) + eval(r),   // l: &Box<Expr>，会自动转换为 &Expr
    }
}

let e = Expr::Add(Box::new(Expr::Num(1)), Box::new(Expr::Num(2)));
assert_eq!(eval(&e), 3);
```

查询计划、语法树以及其他所有递归的数据结构，采用的都是这种模式。

### 3.3 `Rc<T>` / `Arc<T>`：共享所有者（引用计数）

多个所有者共同拥有一份数据；只有当**最后一个**所有者离开时，数据才会被释放。`clone()` **只复制指针并将计数加 1**，数据本身不会被复制。
`Rc` 使用非原子计数，只能用于单线程；`Arc` 使用原子计数，可以跨线程使用（由编译器强制保证：`Rc` 不是 `Send`，见 §10）。其内容是**只读**的。
相关类型：`Arc<[T]>` / `Arc<str>` 是共享的不可变切片 / 字符串（`Arc::from(vec)`）；`Weak<T>` 不拥有数据，也不会使数据保持存活，它只计入弱引用计数（见下图中的 `weak = 0`）；`upgrade()` 返回 `Option<Arc<T>>`；`Weak` 用于打破循环引用。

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
let b = Arc::clone(&a);                    // 复制指针，计数加 1；Vec 本身没有被复制
assert_eq!(Arc::strong_count(&a), 2);
assert!(Arc::ptr_eq(&a, &b));              // 两者指向同一块堆内存
drop(b);
assert_eq!(Arc::strong_count(&a), 1);
```

- Java 中的引用天然就是“共享所有者 + 垃圾回收”。在 Rust 中，共享所有权必须**显式**写成 `Arc`，所以**看到 `Arc`，就知道“这里有多方共享”**。
- **审核要点：要看 `.clone()` 克隆的是什么类型。** `Arc` / `Rc`：开销为 O(1)，没有问题（通常写成 `Arc::clone(&x)`，以示“开销很小”）。`Vec` / `String` / `HashMap` / 大型结构体：**深拷贝**；在热点路径上，要问一句“能否改为借用？”

### 3.4 内部可变性：`Mutex` / `RwLock` / `RefCell` / `Atomic*`

`Arc<T>` 内部的数据是只读的。要修改它，就需要把“借用规则”的检查从**编译期**推迟到**运行期**：

| | 单线程 | 多线程 | 违反规则时 |
|---|---|---|---|
| 任意读写 | `RefCell<T>` | `Mutex<T>` · `RwLock<T>` | `RefCell`：**panic**；`Mutex`：**阻塞等待**（可能死锁） |
| 简单数值 | `Cell<T>` | `AtomicU64` 等 | — |
| 常见组合 | `Rc<RefCell<T>>` | **`Arc<Mutex<T>>`** · `Arc<RwLock<T>>` | |

**请由外向内阅读 `Arc<Mutex<Vec<i32>>>`：** 多方共享 → 同一时刻只允许一方修改 → 数据本身。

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
        let counter = Arc::clone(&counter);        // 每个线程一个句柄
        thread::spawn(move || {                    // move：把句柄的所有权转移进线程
            for _ in 0..1000 {
                *counter.lock().unwrap() += 1;     // lock() 返回守卫；*guard 才是那个 i32
            }
        })
    })
    .collect();
for h in handles {
    h.join().unwrap();
}
assert_eq!(*counter.lock().unwrap(), 4000);
```

- `lock()` 返回的 `MutexGuard` 是一种智能指针（实现了 `Deref` / `DerefMut`），**离开作用域时自动解锁**（RAII，§1）。
- `std::sync::Mutex::lock()` 返回 `Result`：如果某个线程在持有锁时 panic，这把锁就会**中毒**。因此 `lock().unwrap()` 随处可见；也能看到 `.unwrap_or_else(PoisonError::into_inner)`（忽略中毒，继续使用；只有当 panic 不会让受保护的数据停留在更新到一半的状态时，这样做才合理）。
- 与 Java 对比：`Arc<Mutex<T>>` ≈ `synchronized (obj) { .. }`。区别有两点：① 在 Rust 中**锁与数据绑定在一起，不先加锁就无法访问数据**；而在 Java 中，忘记写 `synchronized` 时编译器不会有任何提示。② Rust 的 `Mutex` **不可重入**：同一线程第二次调用 `lock()` 会死锁（或 panic），而 Java 的监视器锁允许重入。

### 3.5 裸指针 `*const T` / `*mut T`

就是 C 语言里的指针：不做借用检查，可以为空，也可能悬空。**创建裸指针是安全的，解引用则需要 `unsafe`。** 它们只出现在外部函数接口（FFI）和底层库中。

```rust
let x = 5;
let p = &x as *const i32;     // 创建裸指针：安全操作
let y = unsafe { *p };        // 解引用：需要 unsafe。编译器不再保证 p 有效
assert_eq!(y, 5);
```

项目可以在工作空间级别配置静态检查 `unsafe_code = "forbid"`：此后 `unsafe` **无法通过编译**，也不能用 `#[allow]` 绕过。因此，PR 中出现 `unsafe`，或者 `Cargo.toml` 中的检查配置被改动，都必须追问。

### 3.6 汇总表

| 类型 | 拥有？ | 共享？ | 可变？ | `x.clone()` 的结果 | Java 中最接近的概念 |
|---|---|---|---|---|---|
| `&T` | 否 | 是 | 否 | 当 `T: Clone` 时，调用 **`T::clone`**（对 `Vec` / `String` 是深拷贝，对 `Arc` 只是计数加 1；见 §6）。若要复制引用本身，请写 `let r2 = r;` | 只读视图 |
| `&mut T` | 否 | 否 | 是 | 同上：调用 `T::clone` | —（没有对应物） |
| `Box<T>` | 是 | 否 | 是 | 一个新的 `Box`，其中是 `T::clone` 的结果 | 唯一的引用 |
| `Rc<T>` | 是 | 是 | 否 | 另一个句柄，计数加 1 | — |
| `Arc<T>` | 是 | 是 | 否 | 另一个句柄，原子计数加 1 | 普通引用 |
| `Arc<Mutex<T>>` | 是 | 是 | 是（运行期独占） | 另一个句柄，计数加 1 | `synchronized (obj)` |
| `*mut T` | 否 | — | 是 | 复制指针（裸指针是 `Copy`） | C 指针 / `Unsafe` |

> **智能指针**：实现了 `Deref`（使它“透明”，§6）和 `Drop`（离开作用域时自动清理，§1）的类型。多数智能指针拥有其数据（`Box`、`Rc`、`Arc`、`String`、`Vec`）；`MutexGuard` 则只是借用 `Mutex`，并负责解锁。

---

## 4. 移动、复制与克隆

**赋值、参数传递和返回都会“移动”值**：只复制栈上的那几个字节，**源变量随即失效**。
例外：`Copy` 类型（整数、浮点数、`bool`、`char`、`&T`，以及仅由这些类型构成的元组、数组和标注了 `#[derive(Copy)]` 的结构体）按位复制，复制之后两份都仍可使用。`Clone` 是显式复制，其开销取决于具体类型（`String` 是深拷贝，`Arc` 只是计数加 1）。

```text
let a = String::from("hi");

 a: [ ptr | len | cap ] -----> "hi"
          |
          |   let b = a;
          v
 a: [ X ]
 b: [ ptr | len | cap ] -----> "hi"
```

这样设计的原因：如果 `a` 和 `b` 都有效，它们在离开作用域时就都会释放同一块堆内存（重复释放）。移动使“恰好一个所有者”这一点在编译期就可以得到证明。

```rust
let n = 5;
let m = n;                    // i32 是 Copy：n 仍然可用
assert_eq!(n + m, 10);

let s = String::from("hi");
let t = s.clone();            // Clone：显式的深拷贝，有开销
let u = s;                    // 移动：s 此后失效
assert_eq!(t, u);
```

```rust,compile_fail,E0382
let s = String::from("hi");
let u = s;
println!("{s}");              // ❌ 编译错误：borrow of moved value: `s`
```

### `move` 关键字（闭包）

`move |..| ..` 会**把闭包用到的所有外部变量都移动进闭包**。闭包不再借用局部变量，因此可以脱离当前函数继续存在（`thread::spawn` / `tokio::spawn` 要求如此）。如果移动之后还要继续使用同一个 `Arc`，应先对它调用 `Arc::clone`，再移动克隆出来的那一份（参见 §3.4 的示例）。

```rust
let name = String::from("rust");
let greet = move || format!("hi {name}");     // name 被移动进了闭包
// println!("{name}");                        // ❌ name 已经被移动
assert_eq!(greet(), "hi rust");
```

### 函数签名就是契约

```rust
fn consume(v: Vec<i32>) -> usize { v.len() }       // 取得所有权：调用者之后不能再使用 v
fn read(v: &[i32]) -> i32 { v.iter().sum() }       // 借用，用于读取
fn modify(v: &mut Vec<i32>) { v.push(0) }          // 借用，用于写入
fn first(v: &[i32]) -> &i32 { &v[0] }              // 返回借来的一部分（受生命周期约束，§5）
```

方法的接收者也遵循同样的规则：`&self` 表示读取，`&mut self` 表示修改，`self` 表示消耗（之后该值就不存在了，例如 `into_iter()`，或建造者模式中的 `.build()`）。Java 中的 `this` 永远是“共享引用”，Rust 则把它明确地写了出来。

### 命名约定（阅读 API 时据此推断语义）

| 前缀 / 后缀 | 含义 | 示例 |
|---|---|---|
| `as_` | 开销小：借用 → 借用（视图） | `as_str` `as_slice` |
| `to_` | 开销大：借用 → 新的、拥有所有权的值（复制 / 转换） | `to_string` `to_owned` `to_vec` |
| `into_` | 消耗 `self`，转换成别的类型 | `into_iter` `into_bytes` |
| `_mut` | 可变版本 | `iter_mut` `get_mut` |
| `try_` | 返回 `Result` | `try_from` `try_into` |

---

## 5. 借用检查器与生命周期

### 5.1 借用规则

任一时刻：**可以有任意多个 `&T`，或者一个 `&mut T`，但二者不能同时存在**。引用从创建开始，到**最后一次使用**为止都是有效的（而不是到作用域结束）。

```rust,compile_fail,E0502
let mut v = vec![1, 2, 3];
let first = &v[0];            // 只读借用开始
v.push(4);                    // ❌ 需要 &mut v；push 可能重新分配内存，first 会因此悬空
println!("{first}");          // 借用到这里才结束（最后一次使用）
```

Java 中不存在“悬空引用”（引用指向的是堆对象，列表扩容也不会使它失效）；最接近的情形是在遍历集合的同时修改它，从而触发 `ConcurrentModificationException`。Rust 把这一整类问题都提前到了编译期。修复方法：缩短借用的范围。

```rust
let mut v = vec![1, 2, 3];
let first = v[0];             // i32 是 Copy：把值复制出来，借用立即结束
v.push(4);
assert_eq!((first, v.len()), (1, 4));
```

### 5.2 生命周期 `'a`：标注引用的有效范围

- `'a` 是一个**标注**，既不是类型，也不是对象。它**在运行期不存在**，只是告诉编译器“这几个引用的有效期相互关联”。
- 阅读方法：

```rust
fn longest<'a>(x: &'a str, y: &'a str) -> &'a str {
    if x.len() >= y.len() { x } else { y }
}
// 读作：返回值借用自 x 或 y，因此它不能比两者中存活较短的那个活得更久
```

- **省略规则**（所以 95% 的代码里看不到 `'a`）：只有一个输入引用时，输出借用自它；有 `&self` 时，输出借用自 `self`（而不是其他参数）。
- 结构体上的 `<'a>`（例如 `Timer<'a>`）表示“这个结构体不能比它所借用的数据活得更久”。`'_` 是匿名生命周期，由编译器推断。
- `'static` 表示在整个程序运行期间都有效，例如字符串字面量。**作为约束，`T: 'static` 的含义是“T 不包含生命周期较短的借用”，而不是“T 永远存活”。** `tokio::spawn` / `thread::spawn` 要求 `'static`，所以传给 `spawn` 的闭包必须用 `move` 把拥有所有权的数据（`Arc`、`String`）移动进去，而不能借用局部变量：

```rust,compile_fail,E0373
let v = vec![1, 2, 3];
let h = std::thread::spawn(|| println!("{v:?}"));   // ❌ 闭包借用了 v，但线程可能比 v 活得更久
h.join().unwrap();                                   // 修复：把 || 改成 move ||
```

```rust,compile_fail,E0515
fn upper_first(words: &[String]) -> &str {
    let up = words[0].to_uppercase();   // 函数内部新建的 String
    &up                                 // ❌ 返回了指向局部变量的引用：函数结束时它就被销毁了
}
```

**审核要点**：业务结构体上的 `<'a>`、`Box::leak`，或者大量出现的 `'static`，通常是智能体为了让代码通过编译而强行加上去的；参见 §12。

编译错误对照表（以及如何判断智能体惯用的“修复”是否合理）见**附录 A**。

---

## 6. 自动解引用

智能指针（`Box`、`Rc`、`Arc`、`String`、`Vec`、`MutexGuard` 等）都实现了 `Deref` trait，它向编译器声明“我内部包含的是一个 `Target`”（`String` → `str`，`Vec<T>` → `[T]`，`Arc<T>` → `T`）。在此基础上，有两种相互独立的机制使智能指针变得“透明”：

1. **方法调用 `x.m()` / 字段访问 `x.f`**：编译器先尝试 `x` 本身，再尝试 `&x`，然后是 `&mut x`；如果都不匹配，就沿着 `Deref` **剥掉一层**（`*x`）后重试，直到找到匹配项，或者没有可剥的层为止。第一个匹配的方法生效。
2. **解引用强制转换**（发生在函数参数 / 带类型标注的位置）：只要 `A: Deref<Target = B>`，`&A` 就会自动变成 `&B`，必要时可以经过多层。常见的有：`&String → &str`、`&Vec<T> → &[T]`、`&Box<T> → &T`、`&Arc<T> → &T`。

以 `data: Arc<Mutex<Vec<i32>>>` 为例，`data.lock().unwrap().push(3)` 的查找过程如下：

| 调用 | 按尝试顺序排列的候选类型 | 结果 |
|---|---|---|
| `.lock()` | `Arc<Mutex<..>>`，然后（解引用一次后）是 `Mutex<..>` | `Arc` 没有 `lock`；`Mutex::lock(&self)` 匹配，并自动加上 `&` |
| `.unwrap()` | `Result<MutexGuard<..>, ..>` | 直接在 `Result` 上找到；得到 `MutexGuard<Vec<i32>>` |
| `.push(3)` | `MutexGuard<..>`，然后（解引用一次后）是 `Vec<i32>` | `MutexGuard` 没有 `push`；`Vec::push(&mut self)` 匹配，并自动加上 `&mut` |

```rust
use std::rc::Rc;

let nested: Rc<Box<String>> = Rc::new(Box::new("hi".to_string()));

assert_eq!(nested.len(), 2);       // 方法调用：Rc → Box → String 依次自动解引用，找到 String::len

fn show(s: &str) -> usize { s.len() }
assert_eq!(show(&nested), 2);      // 参数传递：&Rc<Box<String>> 被强制转换成 &str
```

**因为编译器先尝试 `x` 本身，所以 `arc.clone()` 的开销很小**：第一个候选类型 `Arc<T>` 上就已经有 `clone`，查找过程根本不会走到内部的 `T`：

```rust
use std::sync::Arc;

let a = Arc::new(vec![1, 2, 3]);
let b = a.clone();            // 在 Arc 本身上就匹配到 clone：只是计数加 1
let c = (*a).clone();         // 显式解引用到 Vec：这才是深拷贝
assert!(Arc::ptr_eq(&a, &b));
assert_eq!(Arc::strong_count(&a), 2);   // c 是独立的 Vec，不计入计数

let v = vec![1, 2, 3];
let r = &v;
let w = r.clone();            // 对 &Vec 调用 clone：得到一个新的 Vec（深拷贝），而不是复制引用
assert!(!std::ptr::eq(w.as_ptr(), v.as_ptr()));
```

**对引用 `&T`（`T: Clone`）调用 `.clone()`，调用的是 `T::clone`，而不会复制指针**：对 `Vec` / `String` 来说就是深拷贝。智能体常常在 `&T` 上写 `.clone()` 来绕过借用检查器（§12）。如果要复制引用本身，直接赋值即可：`let r2 = r;`（`&T` 是 `Copy`）。

### 什么时候必须自己写 `*`

自动解引用发生在**方法调用 / 字段访问**时；解引用强制转换发生在**目标类型已知的位置**（函数参数、带类型的 `let`、结构体字段、返回值）。除此之外，都需要自己写 `*`：

- **通过指针赋值**：`*counter += 1`，`*guard = x`。
- **比较运算符**：当 `x: &i32` 时，`x > 2` 无法编译，必须写成 `*x > 2`（算术运算如 `&i32 * i32` 已有现成的实现，可以直接写）。
- **迭代器闭包的参数**：`iter()` 产出 `&T`，而 `filter` 的参数又多了一层 `&`，所以常常能看到 `|&x|`、`**x`、`*x`。

```rust,compile_fail,E0308
let v = vec![1, 2, 3];
let n = v.iter().filter(|x| x > 2).count();    // ❌ x: &&i32，不能直接与整数比较
// 以下任一种写法都可以修复：|x| **x > 2   |&&x| x > 2   或者先 .copied() 再写 |&x| x > 2（filter 总是传入 &Item）
```

阅读智能体写的链式调用时，请打开 IDE（rust-analyzer）的**类型嵌入提示（`inlay hints`）**：每一步的真实类型（`&&i32` 还是 `i32`）一目了然。GitHub 的 PR 代码变更页面上**没有**类型提示：遇到复杂的链式调用，请把分支检出到本地，用 IDE 打开查看。

---

## 7. trait：不是“重载”，而是“按类型选择实现”

Rust **没有方法重载，也没有继承**。“这个类型能做什么”由 **trait** 描述，用 `impl Trait for Type` 来实现；具体运行哪个实现，由**类型**决定（在编译期），有时甚至由**期望的返回类型**决定。

| | Java 的重载 / 重写 | Rust 的 trait |
|---|---|---|
| 同名但参数不同 | `print(int)` 与 `print(String)`，由编译器按实参类型选择 | ❌ 不允许。改用 trait + 泛型：**按类型选择实现** |
| 多态 | 子类重写；在运行期按对象的实际类型解析 | 泛型：编译期单态化；`dyn Trait`：运行期查虚表 |
| 给已有类型添加方法 | 做不到（需要工具类或包装类） | ✓ `impl MyTrait for String`（孤儿规则：trait 和类型中至少有一个定义在当前 crate 内） |
| 按返回类型选择 | ❌ | ✓ `parse`、`collect`、`into`、`default` |

trait ≈ Java 的 `interface`（含默认方法）≈ Scala 的 `trait` ≈ **Scala 的类型类**，三者合而为一：`impl Describe for i32` ≈ `given Describe[Int]`（Scala 2 中是 `implicit`），`fn show<T: Describe>` ≈ `def show[T: Describe]`。区别在于：Rust 的实现是**全局唯一**的（每个 trait 与类型的组合只能有一个实现），也没有局部作用域内的隐式实例，因此不存在隐式歧义。

```rust,compile_fail,E0592
struct Printer;
impl Printer {
    fn show(&self, _x: i32) {}
    fn show(&self, _x: &str) {}     // ❌ 方法同名：不支持按参数类型重载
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

fn show<T: Describe>(x: T) -> String { x.describe() }     // 编译期根据 T 的具体类型选择实现

assert_eq!(show(7), "int 7");
assert_eq!(show("a".to_string()), "string a");
```

调用 trait 方法要求该 trait **在作用域内**（需要 `use`）；如果看到 `no method named .. found`，有可能只是漏写了 `use`。

### 7.1 静态分派与动态分派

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

fn total_static<T: Shape>(xs: &[T]) -> f64 { xs.iter().map(|s| s.area()).sum() }   // 同质：全是同一个 T
fn total_dyn(xs: &[Box<dyn Shape>]) -> f64 { xs.iter().map(|s| s.area()).sum() }    // 异质：Rect 与 Square 混在一起

assert_eq!(total_static(&[Square(2.0), Square(3.0)]), 13.0);
let mixed: Vec<Box<dyn Shape>> = vec![Box::new(Rect { w: 1.0, h: 2.0 }), Box::new(Square(2.0))];
assert_eq!(total_dyn(&mixed), 6.0);
```

- 泛型（`T: Trait` / `impl Trait`）：零开销，可以内联，但二进制体积会变大。可类比 C++ 模板（Java 的泛型是类型擦除的，与此不同）。
- `dyn Trait`（即“trait 对象”；如 `Box<dyn T>`、`Arc<dyn T>`、`&dyn T`）：一次间接调用，不能内联。可类比 Java 的接口调用。**适用于运行期才能确定具体实现的场景**：例如由 `main` 根据配置选定并保存的 `Arc<dyn Store>`，此后代码只面向 trait。

### 7.2 按“返回类型”选择（Java 工程师最不熟悉的一点）

```rust
use std::collections::HashSet;

let n: i32 = "42".parse().unwrap();                 // parse 产出什么，由左边的类型决定
let m = "42".parse::<u8>().unwrap();                // 也可以用 ::<T>（俗称 turbofish）显式指定
let v: Vec<i32> = (1..4).collect();                 // collect 构建哪种集合，由类型决定
let set: HashSet<i32> = (1..4).collect();
let s: String = "abc".into();                       // into 的目标类型来自上下文
let d: (i32, String, bool) = Default::default();
assert_eq!((n, m, v.len(), set.len(), s.as_str(), d.0), (42, 42, 3, 3, "abc", 0));
```

Java 需要 `parseInt` / `parseLong` / `parseDouble` 三个方法；Rust 只有一个泛型方法，由它根据目标类型去查找对应的 `FromStr` 实现。在 Scala 中，对应的机制是隐式解析加返回类型推断（`Factory` / `summon`）。

**阅读方法**：看到 `.parse()`、`.collect()`、`.into()`、`.sum()`、`Default::default()`、`serde_json::from_str(..)` 时，要**去找类型标注**（`let x: T`、`::<T>`、函数的返回类型、字段类型）。真正决定行为的就是它。

### 7.3 最常见的 trait

| trait | 作用 | Java / Scala 中的对应物 |
|---|---|---|
| `Debug` / `Display` | `{:?}` 调试输出 / `{}` 面向用户的输出 | `toString`（拆成了两个） |
| `Clone` / `Copy` | 显式复制（开销取决于类型）/ 隐式按位复制 | `clone()` / 值类型 |
| `PartialEq` `Eq` `Hash` | `==` 与哈希 | `equals`、`hashCode`。`==` 是**值比较**，而不是引用同一性比较 |
| `PartialOrd` `Ord` | 比较与排序 | `Comparable` / `Ordering` |
| `Default` | 默认值 | 无参构造函数 |
| `From` / `Into` / `TryFrom` | 类型转换。实现了 `From` 就自动获得 `Into`；`?` 用它来转换错误类型 | 隐式转换（显式的版本） |
| `Iterator` / `IntoIterator` | 迭代 / 可用于 `for` 循环 | `Iterator` / `Iterable` |
| `Drop` | 离开作用域时的清理（§1） | `AutoCloseable`，但是自动执行 |
| `Send` / `Sync` | 可以移动到另一个线程 / 可以通过引用在线程间共享（§10） | 无 |
| `Serialize` / `Deserialize` | serde 序列化 | Jackson / circe 的编解码器 |
| `#[derive(..)]` | 在编译期生成 `Debug`、`Clone`、`Copy`、`PartialEq`、`Eq`、`Hash`、`PartialOrd`、`Ord`、`Default`（以及 serde 的两个 trait）的实现 | Scala 的 `case class` 自动生成 `equals`、`toString`、`copy` |

### 7.4 阅读泛型签名

```rust
use std::fmt::Debug;

fn log_all<I, T>(items: I) -> usize
where
    I: IntoIterator<Item = T>,     // I 可以产出 T
    T: Debug,                      // T 可以用 {:?} 打印
{
    items.into_iter().inspect(|t| println!("{t:?}")).count()
}
assert_eq!(log_all(vec![1, 2, 3]), 3);
```

`where` 只是把约束挪到了末尾；`Item = T` 是关联类型（≈ Scala 的抽象类型成员）；返回值位置的 `impl Trait` 表示“返回某个实现了该 trait 的具体类型，调用者不关心具体是哪一个”。
参数位置的 `impl Trait` 是匿名泛型：`fn f(x: impl IntoIterator<Item = u8>)` ≈ `fn f<I: IntoIterator<Item = u8>>(x: I)`。`F: Fn(A) -> Fut, Fut: Future<Output = B>` 读作“接收一个返回 `Future` 的函数”；调用时传入 `|a| async move { .. }` 即可。

---

## 8. 枚举、模式匹配、`Option`、`Result` 与 `?`

`enum` 是带数据的“和类型”，≈ Scala 的 `sealed trait` + `case class`。`match` **必须穷尽所有情况**。**没有 `null`**：用 `Option<T>` 代替。**没有异常**：用 `Result<T, E>` 代替（≈ `Either`）；不可恢复的错误是 `panic!`（≈ 没有人捕获的 `RuntimeException`：它会终止当前线程 / 任务）。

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
// 同样的结构，用 Scala 表示
sealed trait Query
case class Simple(table: String) extends Query
case class Unary(op: String, child: Query) extends Query
case class Binary(op: String, left: Query, right: Query) extends Query
```

在 `match q`（其中 `q` 是 `&Query`）里绑定出来的 `child` 会自动成为引用 `&Box<Query>`（默认绑定模式），随后通过 §6 的解引用强制转换，传给 `depth(&Query)`。

### `?` = 提前返回（≈ `flatMap` / `for` 推导式）

```rust
use std::num::ParseIntError;

fn sum(a: &str, b: &str) -> Result<i32, ParseIntError> {
    let x: i32 = a.parse()?;       // 遇到 Err 就提前返回 Err；遇到 Ok 就取出其中的值
    let y: i32 = b.parse()?;
    Ok(x + y)                      // 最后一个表达式（没有分号）就是返回值
}
assert_eq!(sum("1", "2"), Ok(3));
assert!(sum("1", "x").is_err());
```

`?` 会调用 `From::from(err)` 来转换错误类型，自定义错误枚举正是这样使用的。**常见的约定：库 crate 用 `thiserror` 定义错误枚举，只有二进制程序使用 `anyhow`。**

```rust
#[derive(Debug, thiserror::Error)]
enum LoadError {
    #[error("bad number: {0}")]
    Parse(#[from] std::num::ParseIntError),    // #[from] 会生成 From，使 ? 能够自动转换
    #[error("negative: {0}")]
    Negative(i32),
}

fn load(s: &str) -> Result<i32, LoadError> {
    let n: i32 = s.parse()?;                   // ParseIntError 自动变成 LoadError::Parse
    if n < 0 { Err(LoadError::Negative(n)) } else { Ok(n) }
}
assert!(matches!(load("x"), Err(LoadError::Parse(_))));
assert!(matches!(load("-1"), Err(LoadError::Negative(-1))));
```

### `Option` / `Result` 速查（智能体写的代码里随处可见）

| Scala 的 `Option` / `Either` | Rust |
|---|---|
| `map(f)` | `map(f)` |
| `flatMap(f)` | `and_then(f)` |
| `getOrElse(d)`（传名参数） | `unwrap_or(d)` / `unwrap_or_else(\|\| d)`（带 `_else` 后缀表示传入闭包，惰性求值） |
| `orElse(o)` | `or(o)` / `or_else(\|\| o)` |
| `toRight(e)` | `ok_or(e)` / `ok_or_else(\|\| e)`：`Option` → `Result` |
| `left.map(f)` | `map_err(f)`：只改变错误类型 |
| `toOption` | `.ok()`（丢弃错误） |
| `fold(z)(f)` · `exists(p)` | `map_or(z, f)` · `is_some_and(p)` |
| `traverse` | `iter.map(f).collect::<Result<Vec<_>, _>>()?`：全部成功才得到 `Ok`，遇到第一个 `Err` 即停止 |
| `get`（会抛出异常） | `unwrap()` / `expect("msg")`（会 panic） |

对于 `Result`，`unwrap_or_else` / `or_else` 的闭包会接收错误值（`|e| ..`）；`Either.fold(fl, fr)` ≈ `map_or_else(fl, fr)`。

`as_ref()`：`Option<T>` → `Option<&T>`，借用内部的值而不移动它（常用来避免 `E0507`）；`as_deref()`：`Option<String>` → `Option<&str>`。`Type::func`、枚举变体和 `str::len` 都可以直接作为函数值传给 `map` / `map_err`。

```rust
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Error { Missing(String), Parse(String) }

fn port(cfg: &HashMap<String, String>) -> Result<u16, Error> {
    let raw = cfg.get("port")                                    // Option<&String>
        .ok_or_else(|| Error::Missing("port".into()))?;          // None -> Err，再由 ? 向外传播
    raw.parse::<u16>().map_err(|e| Error::Parse(e.to_string()))  // 只改变错误类型；成功值原样通过
}

let mut cfg = HashMap::new();
assert_eq!(port(&cfg), Err(Error::Missing("port".into())));
cfg.insert("port".to_string(), "80".to_string());
assert_eq!(port(&cfg), Ok(80));

let all: Result<Vec<i32>, _> = ["1", "2", "x"].iter().map(|s| s.parse::<i32>()).collect();
assert!(all.is_err());                                    // 有一个失败，整体就是 Err

let name: Option<String> = Some("rust".into());
assert_eq!(name.as_deref().map(str::len), Some(4));       // as_deref 只借用不移动；str::len 作为函数值传给 map
assert_eq!(name.as_deref(), Some("rust"));                // name 仍然可用
```

其他常见写法：`if let Some(x) = opt { .. }`；`let Some(x) = opt else { return .. };`（`let`-`else` 语法）；`if let Some(x) = a && x > 2 { .. }`（`let` 链，需要 edition 2024）。

**审核要点**：`unwrap()` / `expect()` 相当于“抛出未检查异常”。在测试中没有问题；在请求路径上则会引发 panic（§12）。`match` 中的 `_ =>` 分支会让日后新增的变体静默地落入默认分支；对于会不断演进的枚举，应显式列出每一个变体。

---

## 9. 闭包与迭代器

Rust 的迭代器与 Java 的 `Stream`、Scala 的 `Iterator`（或 `.view`）很相似：同样是**惰性**的，由 `collect`、`sum`、`count`、`for_each` 等“终端操作”驱动（只调用 `map` 却无人消费，什么也不会发生，编译器会给出警告）。唯一新增的内容是**所有权**：

| 方法 | 产出 | 对集合的影响 |
|---|---|---|
| `iter()` | `&T` | 借用；集合依然存在 |
| `iter_mut()` | `&mut T` | 独占借用；可以原地修改 |
| `into_iter()` | `T` | **消耗**集合；元素被移出 |
| `.cloned()` / `.copied()` | `&T → T` | 复制元素 |

```rust
let mut v = vec![1, 2, 3];

let doubled: Vec<i32> = v.iter().map(|x| x * 2).collect();            // x: &i32（&i32 * i32 已有实现，因此不必写 *x）
v.iter_mut().for_each(|x| *x += 10);                                   // x: &mut i32，写入时需要显式的 *
let big: Vec<i32> = v.into_iter().filter(|&x| x > 11).collect();       // 消耗 v；filter 的参数是 &i32，|&x| 把它解构成 i32
// 此时 v 已被移动，不能再使用

assert_eq!(doubled, [2, 4, 6]);
assert_eq!(big, [12, 13]);
```

**闭包**按其用法决定捕获变量的方式：只读 → 借用，修改 → 独占借用，消耗 → 取得所有权。`move |..| ..` 会强制全部取得所有权（线程和异步任务必须这样，参见 §3.4 与 §5.2）。
闭包 trait：`Fn`（只读捕获，可以调用多次）⊂ `FnMut`（可以修改）⊂ `FnOnce`（可能消耗，只能调用一次）。签名中的 `impl Fn(i32) -> i32`、`F: FnMut(&T)` 和 `Box<dyn Fn(..) + Send>`，都只是在表达“接收这样一个函数”。

---

## 10. 并发与异步（服务端代码的主体）

### 10.1 `Send` 与 `Sync`：在编译期杜绝数据竞争

- **`Send`**：值可以被**移动**到另一个线程。**`Sync`**：`&T` 可以被**多个线程共享**。
- 编译器会自动推导这两个 trait。`Rc` 和裸指针既不是 `Send` 也不是 `Sync`；`RefCell` / `Cell` 是 `Send`（可以移动到另一个线程），但不是 `Sync`（不能被多个线程共享）；标准库的 `MutexGuard` 不是 `Send`。
- 签名中的 `T: Send + Sync + 'static` 读作：“这个 `T` 可以被移动到任意工作线程，并且不借用局部变量”。

```rust,compile_fail,E0277
use std::rc::Rc;
let rc = Rc::new(5);
std::thread::spawn(move || println!("{rc}"));    // ❌ 编译错误：`Rc<i32>` cannot be sent between threads safely
```

### 10.2 `async` / `await`

- `async fn f() -> T` 实际上返回一个 `Future`。**`Future` 是惰性的**：调用 `f()` 什么也不会执行，直到它被 `.await`（或交给 `tokio::spawn`）。
  对比：Java 的 `CompletableFuture` 和 Scala 的 `Future` 是**及早求值**的（创建时就开始运行）；Scala 的 cats-effect `IO` / ZIO 才是惰性的。
- 标准库不带运行时；事实上的标准选择是 **tokio**。`#[tokio::main]` / `#[tokio::test]` 是宏，会生成启动运行时的代码。
- `async { .. }` 块是一个匿名的 `Future`（≈ `IO { .. }`）；`async move { .. }` 会把它用到的变量移动进去（即 §4 中的 `move`）。
- `.await` 是一个**挂起点**：当前任务让出所在线程，等 I/O 完成后再恢复。在多线程运行时中，它可能在另一个线程上恢复，因此 `tokio::spawn` 要求 `Future` 是 `Send`，并且所有跨越 `.await` 存活的变量也都必须是 `Send`。
- **销毁一个 `Future` 就等于取消它。** 对于 `select!` 中落选的分支和超时的分支，`.await` 之后的代码永远不会执行。

```rust
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};   // SeqCst：最严格的内存顺序，按此写法即可

static STARTED: AtomicBool = AtomicBool::new(false);

async fn work() -> u32 {
    STARTED.store(true, SeqCst);
    7
}

#[tokio::main]
async fn main() {
    let fut = work();                    // 只是构造出一个状态机；函数体里一行代码都还没有执行
    assert!(!STARTED.load(SeqCst));
    assert_eq!(fut.await, 7);            // .await 才会驱动它执行
    assert!(STARTED.load(SeqCst));
}
```

**异步编程的三条铁律**（审核时逐条核对）：

1. **不要阻塞线程**：`std::thread::sleep`、同步的文件 / 网络 I/O 和繁重的 CPU 计算会占用 tokio 的工作线程，使其他请求陷入停滞。应使用 `tokio::time::sleep` / `tokio::fs`，或者 `spawn_blocking`（例如加载模型文件）。
2. **不要在 `.await` 期间持有 `std::sync::Mutex` 的守卫**：在 `tokio::spawn` 中这会导致编译错误（守卫不是 `Send`）；在其他地方则可能死锁。如果必须在 `.await` 期间持锁，请使用 `tokio::sync::Mutex`；更好的做法是缩小锁的范围（常见的做法是两种锁并用：标准库的那种以 `StdMutex` 之名引入，仅用于永远不会跨越 `.await` 的短临界区）。clippy 的 `await_holding_lock` 也能发现这类问题。
3. **`tokio::spawn` 返回的 `JoinHandle` 是如何处理的？** 任务内部的 panic 会被 tokio 捕获：该任务静默结束，进程继续运行；默认的 panic 钩子只会向 `stderr` 输出一行文字，不会进入 `tracing` 日志或指标。如果没有人对这个句柄调用 `.await`（它会返回 `JoinError`），调用方就永远不知道任务失败了。

另外两个惯用写法：`join!(a, b)` 在**同一个任务内**推进多个 `Future`（并发，但不是跨线程并行）；在 `spawn_blocking(..).await??` 中，第一个 `?` 解包 `JoinError`，第二个 `?` 解包闭包自己返回的 `Result`。

```rust,compile_fail
use std::sync::{Arc, Mutex};

let m = Arc::new(Mutex::new(0));
tokio::spawn(async move {
    let guard = m.lock().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;   // ❌ 守卫在 .await 期间仍然存活：这个 Future 不是 Send
    println!("{}", *guard);
});
```

### 10.3 两个“看起来令人生畏”的写法

**`#[async_trait]`**：trait 中原生的 `async fn` **不能**用作 `dyn Trait`，但服务中经常需要 `Arc<dyn Store>`。`#[async_trait]` 会把每个异步方法改写成返回 `Pin<Box<dyn Future + Send>>`（每次调用多一次堆分配，可以接受）。

```rust,compile_fail,E0038
trait Store {
    async fn get(&self, key: &str) -> Option<String>;
}
fn use_it(_s: &dyn Store) {}        // ❌ 该 trait 不是 dyn 兼容的，因此需要 #[async_trait]
```

用法：在 trait 上以及**每一个 `impl`** 上都加上 `#[async_trait]`。

**`Pin<Box<dyn Future<Output = T> + Send + 'a>>`**：把它读作“一个装箱的 `Future`”即可。`Pin` 的含义是“此后不要再移动它”（`Future` 内部可能存在自引用）；无需深究。递归的异步函数必须在递归处装箱（`Box::pin(..)`）。

---

## 11. 工具链速览（与 sbt 对照）

| Rust | JVM / sbt |
|---|---|
| **crate**（`lib.rs` / `main.rs`） | 一个 sbt 子项目 / jar 包 |
| **工作空间**（根 `Cargo.toml` 中的 `[workspace]`） | 多模块构建 |
| `Cargo.toml` / `Cargo.lock` | `build.sbt` / 锁文件 |
| `[workspace.dependencies]` + `dep.workspace = true` | 集中管理依赖版本 |
| `[features]` | 可选依赖 + 条件编译 |
| `mod` / `use` / `pub` | `package` / `import` / `public`。**默认私有**；`pub(crate)` 表示在 crate 内可见 |
| `cargo fmt` / `cargo clippy` | scalafmt / scalafix + wartremover |
| `cargo deny` | 依赖的许可证 / 漏洞审计 |

- **宏**：名字以 `!` 结尾的（`println!`、`vec!`、`format!`、`assert_eq!`、`matches!`、`info!`）和 `#[..]` 属性（`#[derive]`、`#[test]`、`#[tokio::main]`、`#[async_trait]`）会在编译期展开成代码。阅读时把它们当作函数调用 / 注解即可，不需要展开。
- **会反复遇到的两个库**：`serde`（`#[derive(Serialize, Deserialize)]`，加上 `#[serde(rename_all = "camelCase")]` 之类的属性，≈ Jackson 注解 / circe 的自动派生）；`tracing`（`info!(?x, %y, n = 1, "msg")` 是结构化日志：`?` 按 `Debug` 格式输出，`%` 按 `Display` 格式输出）。
- **以表达式为主**：`if`、`match`、`{}` 都有值；**代码块中不带分号的最后一个表达式就是它的值**。多写一个分号会把它变成 `()`，这是类型错误的常见来源。
- **默认不可变**：`let x` 不可变，`let mut x` 可变；重复写 `let x = ..` 会**遮蔽**之前的 `x`。
- **结构体更新语法**：`Foo { a: 1, ..other }` ≈ Scala 的 `copy`；你没有写出的字段，按普通赋值的规则取自 `other`（非 `Copy` 的字段会被移动，因此之后 `other` 只有部分字段可用）。**全局单例**：`LazyLock::new(|| ..)` ≈ `lazy val`（首次解引用时初始化）；`OnceLock` 是只能写入一次的单元格（`set` / `get_or_init`），写入之前 `get()` 返回 `None`。
- **测试**：单元测试写在同一个文件里：`#[cfg(test)] mod tests { use super::*; #[test] fn .. }`；`tests/` 目录存放集成测试；`#[tokio::test]` 用于异步测试。
- 典型的项目：`rust-toolchain.toml` 固定工具链版本，`Cargo.toml` 中设置 `edition = "2024"`，持续集成依次运行格式检查、clippy 和测试。

---

## 12. 审核清单：智能体编写的 Rust

### 12.1 先明确：哪些已经有人替你检查过了

| 编译器 / 持续集成已经保证 | 需要人工审核 |
|---|---|
| 释放后使用、重复释放、悬空引用 | **语义是否正确**（PR 的核心） |
| 数据竞争（`Send` / `Sync`） | **panic 路径**：`unwrap` / `expect`、下标访问、除零、`as` 截断 |
| 空指针（没有 `null`） | **性能**：热点路径上的 `clone`、内存分配、`format!`、多余的 `collect` |
| 遗漏的错误 / 枚举变体（`#[must_use]`、`match` 穷尽性检查） | **阻塞与死锁**：异步代码中的阻塞调用、锁的范围、加锁顺序 |
| 格式、clippy `pedantic`、`-D warnings` | **后台任务与取消**：无人看管的 `spawn`、`select!`、无界队列 |
| `unsafe` 被禁止（`forbid` 级别的检查） | **API 设计**：`pub` 的范围、过度抽象 |

**不要在这些事情上花时间**：格式、命名风格，以及 clippy 能发现的问题（`&Vec<T>`、多余的 `return`、`.len() == 0` 等）。持续集成会拦截它们。
**持续集成可能没有覆盖的内容**：请查看你的项目实际执行了哪些检查。常见的缺口：`cargo deny`（许可证与安全公告）经常没有纳入持续集成，新增依赖时请自行运行 `cargo deny check`；`cast_*`、`needless_pass_by_value`、`unnecessary_wraps`、`must_use_candidate` 等较为嘈杂的 `pedantic` 检查也常被设为 `allow`。

### 12.2 按优先级排列的清单

**必查项（正确性 / 稳定性）**

1. **非测试代码中的 `unwrap()` / `expect()` / `panic!` / 下标访问 `v[i]` / 整数除以零。** panic 会终止当前请求或任务（在 tokio 下进程会继续运行，而调用方除非对 `JoinHandle` 调用了 `.await`，否则不会知道）。应要求改为返回 `Result` 并使用 `?`；对于确实成立的不变量，用 `expect("不变量：说明为什么不可能失败")`。整数 `+ - *` 溢出也是同样的问题：调试构建下会 panic，发布构建下则会**静默回绕**；要明确表达意图，请使用 `checked_*` / `wrapping_*` / `saturating_*`。
2. **被吞掉的错误**：`let _ = ..;`、`.ok()`、`unwrap_or_default()`、`Err(_) => {}`，以及没有 `else` 的 `if let Ok(..)`。对每一处都要问：“出错时，业务上应该放行、拒绝，还是告警？”
3. **`as` 类型转换**会静默地截断 / 回绕 / 饱和。项目常常把 clippy 的 `cast_*` 检查设为 `allow`，因此要人工检查；优先使用 `try_from` / `into`：

```rust
assert_eq!(300_i32 as u8, 44);               // 静默截断（300 对 256 取模）
assert_eq!(-1_i32 as usize, usize::MAX);     // 符号位回绕
assert_eq!(1e20_f64 as i32, i32::MAX);       // 浮点转整数：饱和
assert!(u8::try_from(300_i32).is_err());     // 需要检查时，用 try_from
```

4. **输出的确定性**：`HashMap` / `HashSet` 的迭代顺序**每次运行都不同**（随机种子）。凡是会影响输出字节的地方（序列化、日志、输出一致性对比），都必须改用 `BTreeMap` / 排序 / `IndexMap`。
5. **共享的可变状态**：对每一个新增的 `Arc<Mutex<..>>` / `RwLock`，都要问“是否真的有必要共享？”（不可变快照、消息传递、拆分所有权）。锁的范围要小；多把锁要按一致的顺序获取；绝不要在同一线程上重复 `lock()`（`Mutex` 不可重入，会死锁）；标准库的锁不得跨越 `.await`。
6. **RAII 陷阱**：在 `let _ = <刚创建的守卫>;` 中，`_` 不绑定任何变量，所以这个守卫会**当场被销毁**；要写成 `let _guard = ..`，它才会一直存活到作用域结束。对于标准库的锁，rustc 默认会拒绝这种写法（`let_underscore_lock`），但 **tokio 的锁和你自己编写的守卫（例如 `Timer::start(..)`）不会被拦截**：

```rust
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

static DROPPED: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { DROPPED.store(true, SeqCst); }
}

let _ = Guard;                       // `_` 不绑定变量：当场销毁
assert!(DROPPED.load(SeqCst));
DROPPED.store(false, SeqCst);
let _guard = Guard;                  // 有名字的绑定：存活到作用域结束
assert!(!DROPPED.load(SeqCst));
```

7. **异步代码中的阻塞 / 后台任务**：见 §10.2 的三条铁律。另外还要问：通道是否有界（无界 = 没有背压）？外部调用是否设置了超时？被 `select!` 取消的分支是否留下了执行到一半的中间状态？

**应查项（性能 / 设计）**

8. **这个 `.clone()` 是否只是为了绕过借用检查器？** 看类型：`Arc` / `Rc` / `Copy` → 没问题；`Vec` / `String` / `HashMap` / 大型结构体，尤其是出现在循环中或请求路径上 → 追问能否改成 `&T`。
9. **签名中的所有权选择是否合理？** 是否接收了 `String` 却只做读取（应改为 `&str`）？字段是 `Arc<T>`（共享）、`T`（独占）还是 `&'a T`（借用）？返回的是 `Vec` 还是 `impl Iterator`？
10. **可疑信号**：业务结构体上的 `<'a>`、`Box::leak`、大量出现的 `'static`、只有一个实现且无需在测试中替换的 trait、泛型与 `dyn` 混用。这通常是智能体为了通过编译而堆砌出来的；应追问能否改成“直接拥有数据”。
11. **新增的 `#[allow(..)]`**：智能体常用它来抑制警告，而不是修复问题。每一处都需要给出理由。

**快速浏览即可（工程细节）**

12. **`Cargo.toml` 的改动**：对于新增依赖，检查其维护状态、许可证（`cargo deny check`）、是否启用了多余的 `features`，以及版本是否通过 `[workspace.dependencies]` 管理；**在集中配置静态检查的工作空间中，新增的 crate 必须带有 `[lints] workspace = true`**，否则它会绕过 `unsafe_code = forbid` 和 clippy 的配置（cargo 只会打印一条 `missing_lints_inheritance` 警告，持续集成通常不会失败）。
13. 行为的改动是否附带了测试？错误路径和边界情况是否有测试？（测试中使用 `unwrap` 没有问题。）

### 12.3 用一条命令找出高风险关键字

```bash
git diff origin/master...HEAD -- '*.rs' | rg '^\+.*(\.unwrap\(\)|\.expect\(|unsafe|Box::leak|\.clone\(\)|#!?\[allow|\bas (u|i)(8|16|32|64|size)\b|Mutex|RwLock|spawn\()'
```

测试代码会带来噪音（`unwrap` / `clone`），忽略即可；其余每一条命中，都是可以向智能体追问“为什么这样写”的地方。

---

## 13. 阅读真实的服务代码

服务代码由少数几种反复出现的形态拼装而成，要能一眼认出它们：

| 形态 | 审核时看什么 |
|---|---|
| 枚举 = `sealed trait` 对应的代数数据类型；通过 `Box` 实现递归 | 只在类型确实递归的地方使用 `Box`；每个 `match` 都处理了所有变体（兜底的 `_` 会掩盖之后新增的变体） |
| `Arc<dyn Trait>` + `#[async_trait]` | 具体实现只在 `main` 中根据配置选定一次；`#[async_trait]` 同时标注在 trait 和**每一个** `impl` 上 |
| RAII + 带生命周期的结构体 | 像 `Timer<'a>` 这样的守卫借用着它要上报的对象，并在 `Drop` 中完成收尾工作 |
| 递归异步 + `Pin<Box<dyn Future>>` | 递归调用已装箱；签名中带有 `Send` 与 `'a` 约束 |
| `spawn_blocking` | 阻塞或占用大量 CPU 的工作（例如加载模型文件）被移出异步工作线程 |
| `thiserror`（库）/ `anyhow`（二进制程序） | 库返回自己定义的错误枚举；只有 `main` 和胶水代码使用 `anyhow` |

**练习 1：阅读一个函数签名**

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

> `self` 是 `&Arc<Engine>`：必须通过 `Arc` 来调用（`engine.eval(&e)` 会自动对它取引用），需要时用 `Arc::clone(self)` 把共享所有权交给子任务。`e` 借用表达式树。它返回一个装箱的 `Future`：`Send` 表示可以跨线程，`'a` 表示它借用了 `self` 和 `e`，因此不能比它们活得更久。之所以装箱，是因为 `eval` 是**递归**的：编译器无法确定一个自己等待自己的 `async fn` 所产生的 `Future` 的大小，所以递归调用必须经过 `Box`。

**练习 2：阅读一个类型别名及其用法**

```rust
use std::{collections::HashMap, sync::Arc};

use futures::future::{BoxFuture, FutureExt, Shared, TryFutureExt};
use tokio::sync::Mutex;

#[derive(Debug)]
struct LoadError;                                        // 有意不实现 `Clone`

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
        };                                               // ← 守卫在这里被销毁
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

> 这是一个**去重缓存**：第一个到达的请求把这项工作包装成一个 `Shared` 类型的 `Future` 放进映射表；之后具有相同键的请求只需 `.clone()` 这个句柄，等待的就是**同一份计算**，所以这项工作只会执行一次。`Shared` 要求输出可以 `Clone`，因此错误被包装成 `Arc<LoadError>`（`map_err(Arc::new)`）。
> 锁只在查表 / 插入的瞬间持有；**等待结果时锁已经释放**，这是“不要在 `.await` 期间持锁”的一个正面范例。
> 审核时可以追问：条目什么时候会被移除？这里永远不会。作为练习没有问题，但在长期运行的服务中，这就是一个无界增长的缓存。

---

## 14. 学习路径与资源

**第 1 天（约 3 小时）**：阅读 §1–§5。在 [Rust Playground](https://play.rust-lang.org) 中，**把本文每个 `compile_fail` 代码块修改到可以通过编译**，再故意把能通过编译的代码改成无法编译。**仔细阅读编译器的错误信息是最快的学习方式**；Rust 的错误信息以详尽著称，而且常常会直接给出修改建议。
**第 2 天（约 3 小时）**：阅读 §6–§9，并完成 [Rustlings](https://github.com/rust-lang/rustlings) 中 `move_semantics`、`structs`、`enums`、`traits`、`iterators` 和 `smart_pointers` 这几组练习。
**第 3 天（约 3 小时）**：阅读 §10–§13。从你参与的 Rust 项目（或任何活跃的开源 Rust 仓库）中选取一个已合并的 PR，按照 §12 的清单完整审核一遍，并在本地运行该项目的持续集成检查。

**工具**：VS Code + rust-analyzer（或 RustRover），并**打开类型嵌入提示（`inlay hints`）**；用 `cargo expand` 查看宏展开的结果；用 `cargo doc --open` 查看依赖库的文档；用 `cargo tree` 查看依赖树。

**资源**

- [The Rust Programming Language](https://doc.rust-lang.org/book/)（Rust 官方教程）：重点阅读所有权、泛型 / trait / 生命周期、智能指针、无畏并发和异步等章节
- [Comprehensive Rust](https://google.github.io/comprehensive-rust/)（Google 出品；免费，按天编排，适合团队一起学习）
- [Tokio 官方教程](https://tokio.rs/tokio/tutorial)
- [Clippy 检查规则列表](https://rust-lang.github.io/rust-clippy/master/)（审核时可用来查阅某条检查规则存在的原因）
- Jon Gjengset 的“Crust of Rust”系列视频（生命周期、智能指针、通道等）

---

## 附录 A：编译错误速查（以及如何判断智能体惯用的“修复”）

| 错误 | 含义 | 智能体通常的做法 | 审核时要问 |
|---|---|---|---|
| **E0382** use of moved value | 值已被移动 | `.clone()` / 改成借用 / 改用 `Arc` | 克隆的是什么类型？开销大吗？能否改为传 `&`？ |
| **E0502** / **E0499** | `&` 与 `&mut` 冲突 / 出现两个 `&mut` | 缩短借用范围 / 先克隆 / 拆分字段 / 先收集再修改 | 逻辑是否发生了变化？（例如现在用的是过期的快照） |
| **E0505** | 值在被借用期间被移动 | 调整顺序 / 克隆 | 同上 |
| **E0597** / **E0515** | 引用比其指向的数据活得更久 / 返回了指向局部变量的引用 | 返回拥有所有权的类型（`String`）/ `Arc` / `Box::leak` | `leak` 就是内存泄漏；改成拥有所有权的类型，会不会在热点路径上多出一次分配？ |
| **E0373** | 闭包借用了局部变量，却需要跨线程 / 任务 | `move` + 先 `Arc::clone` | 被移动进去的是 `Arc`，还是一大块数据？ |
| **E0277** `Rc` cannot be sent；以及没有错误码的 `future cannot be sent between threads safely` | 非线程安全的类型跨越了线程 / `.await` | `Rc→Arc`、`RefCell→Mutex`、缩小锁的范围 | 是否在 `.await` 期间持有锁？ |
| **E0507** cannot move out of borrow | 试图从 `&T` 中移出字段 | `.clone()` / `mem::take` / `Option::take` | `take` 之后留下的状态（默认值 / `None`）合理吗？ |
| **E0106** missing lifetime specifier | 返回了引用，但编译器无法判断它借用自谁 | 添加 `'a` / 返回拥有所有权的类型 | 是否又在结构体上加了 `<'a>`？ |
| **E0308** mismatched types | 类型不匹配（最常见的是 `&&i32` 与 `i32`） | 添加 `*` / `&` / `.copied()` | — |
| **E0599** no method named .. | 方法不存在 / trait 没有被 `use` | 添加 `use` | — |
| **E0038** not dyn compatible | 该 trait 不能用作 `dyn` | `#[async_trait]` / 改用泛型 | 真的需要动态分派吗？ |
