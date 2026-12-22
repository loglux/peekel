//! The box tree, stage 3 of the layout's design (`docs/internal/layout.md`, "The design of C"): what a part of a book is made of,
//! as boxes with children, between the readers (which write a flat list of `book::Block`, a box opened by `Block::Open` and closed
//! by `Block::Close`) and the layout, which walks it box by box (`book::Builder::lay_out_nodes`).

use crate::book::{Block, BoxStyle};

/// A node of the box tree: a block box with children, or a leaf, one of the readers' blocks (a paragraph, a table, a picture, a
/// space, a mark), by its place in the part's list.
#[derive(Debug, Clone)]
pub(crate) enum Node<'b> {
    Box(BlockBox<'b>),
    Leaf(usize),
}

/// A block box: its style (`Block::Open`), its children, and whether the part closed it (a box left open at the end of a part is
/// drawn as it was: its frame down to where the text stopped, with no bottom, and no margin below).
#[derive(Debug, Clone)]
pub(crate) struct BlockBox<'b> {
    pub(crate) style: &'b BoxStyle,
    pub(crate) children: Vec<Node<'b>>,
    pub(crate) closed: bool,
}

/// The box tree of `blocks` (a part of a book): each `Block::Open` and the blocks up to its `Block::Close` a box, nested as they are;
/// every other block a leaf in its place. A `Close` with no box open stays a leaf (a part begun inside a box), laid out as nothing.
pub(crate) fn tree_of(blocks: &[Block]) -> Vec<Node<'_>> {
    // the boxes open, outermost first, each with the nodes gathered in it so far
    let mut open: Vec<(&BoxStyle, Vec<Node<'_>>)> = Vec::new();
    let mut top: Vec<Node<'_>> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        match block {
            Block::Open(style) => open.push((style, Vec::new())),
            Block::Close if !open.is_empty() => {
                if let Some((style, children)) = open.pop() {
                    let node = Node::Box(BlockBox {
                        style,
                        children,
                        closed: true,
                    });
                    open.last_mut().map_or(&mut top, |(_, c)| c).push(node);
                }
            }
            _ => open.last_mut().map_or(&mut top, |(_, c)| c).push(Node::Leaf(index)),
        }
    }
    // boxes the part left open, closed innermost first, not drawn closed
    while let Some((style, children)) = open.pop() {
        let node = Node::Box(BlockBox {
            style,
            children,
            closed: false,
        });
        open.last_mut().map_or(&mut top, |(_, c)| c).push(node);
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Span, Style};

    fn text(t: &str) -> Block {
        Block::Paragraph {
            spans: vec![Span {
                text: t.to_string(),
                ..Span::default()
            }],
            style: Style::body(),
        }
    }

    fn open() -> Block {
        Block::Open(Box::default())
    }

    /// The shape of a tree, for tests: a leaf `.` (an end alone `e`), a box `(...)` closed or `[...` left open.
    fn shape(nodes: &[Node<'_>], blocks: &[Block]) -> String {
        nodes
            .iter()
            .map(|n| match n {
                Node::Leaf(i) if matches!(blocks[*i], Block::Close) => "e".to_string(),
                Node::Leaf(_) => ".".to_string(),
                Node::Box(b) if b.closed => format!("({})", shape(&b.children, blocks)),
                Node::Box(b) => format!("[{}", shape(&b.children, blocks)),
            })
            .collect()
    }

    #[test]
    fn boxes_nest_as_they_are_and_the_rest_are_leaves() {
        let blocks = vec![
            text("a"),
            open(),
            text("b"),
            open(),
            text("c"),
            Block::Close,
            Block::Close,
            text("d"),
        ];
        assert_eq!(shape(&tree_of(&blocks), &blocks), ".(.(.)).");
        assert_eq!(shape(&tree_of(&[]), &[]), "");
    }

    #[test]
    fn a_part_begun_inside_boxes_keeps_their_ends_as_leaves_and_one_left_open_is_open() {
        let blocks = vec![
            text("a"),
            Block::Close,
            Block::Close,
            open(),
            text("b"),
            open(),
            text("c"),
        ];
        assert_eq!(shape(&tree_of(&blocks), &blocks), ".ee[.[.");
    }
}
