# One

Two words
on two lines, then a hard  
break and another\
one.

## Two ##
### Three
#### Four
##### Five
###### Six

Setext
======

Under
-----

***

=====
- a
- b
  - c
    1. d
    2. e
- f

3. three
4. four

=====
- loose

- items

  with two paragraphs

=====
- [ ] open
- [x] done **now**
  - [ ] nested
- plain

=====
1. [x] first

2. [ ] second

   more
=====
> quoted
> **words**
>
> - in a list
>
> > deeper
> ### Head
=====
```rust title="x"
fn main() {
    println!("<b>&amp;");
}
```

    indented <b>
    code

~~~
no language
~~~

- item

  ```ts
  const a = 1;
  ```

  after
=====
| a | b | c |
|:--|:-:|--:|
| 1 | `x|y` | **3** |
| only |
| [l](https://a.io) | a\|b | see <br> it |

| lone |
|------|
=====
A note[^1] and another[^big] and again[^1] and none[^x].

[^1]: The first.
[^big]: The big one.

    With two paragraphs.

After.
=====
[ref] and [text][Ref] and ![pic][ref] and [missing].

[ref]: https://example.com/a "Title"
=====
* one
+ two
- three

text
- interrupts
1) paren
=====
> [!NOTE]
> A callout is a quote.

---

| not a table

- 

- after an empty one

```sh
never closed