use rune::el;

use super::{Block, fit, is_address, is_fence, stack};
use crate::tree::{Node, Paths, parse};

#[test]
fn the_ends_of_a_stack_keep_their_margins() {
    let blocks = vec![Block::new(el(), 16.0, 8.0), Block::new(el(), 24.0, 12.0)];
    let stack = stack(blocks);
    assert_eq!((stack.rows.len(), stack.top, stack.bottom), (2, 16.0, 12.0));
}

#[test]
fn a_picture_shrinks_to_its_room_and_never_grows() {
    assert_eq!(fit((640.0, 320.0), (736.0, 160.0)), (320.0, 160.0));
    assert_eq!(fit((1000.0, 100.0), (500.0, 288.0)), (500.0, 50.0));
    assert_eq!(fit((20.0, 10.0), (736.0, 288.0)), (20.0, 10.0));
}

#[test]
fn a_link_of_its_own_address_may_break_anywhere() {
    assert!(is_address("https://a.b/c") && is_address("HTTP://a.b") && is_address("www.a.b"));
    assert!(!is_address("the notes") && !is_address("a.b/c"));
}

#[test]
fn only_a_pre_holding_code_alone_is_a_block_of_it() {
    let fence = |source: &str| {
        let nodes = parse(source, Paths::Off, false);
        nodes
            .iter()
            .filter_map(Node::el)
            .filter(|e| e.tag == "pre")
            .all(is_fence)
    };
    assert!(fence("```sh\nls\n```") && fence("<pre><code>ls</code></pre>"));
    assert!(!fence("<pre>words</pre>") && !fence("<pre>\n\n<code>ls</code>\n</pre>"));
}
