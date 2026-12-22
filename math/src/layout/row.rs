//! `mrow` (MathML Core 3.3.1.2) and what is laid out as it, with the spacing of operators: an embellished operator (3.2.4.1)
//! gets its `lspace` before it and its `rspace` after it, unless the row is itself an embellished operator (its parent spaces
//! it); a slanted child (not an operator, with an italic correction) is followed by its correction. Its stretchy operators
//! are stretched along the block axis to the height of the rest (3.3.1.1).

use super::{Laid, Layout, LayoutError, Stretch};
use crate::read::{Element, NodeId};
use crate::style::Style;

impl Layout<'_> {
    /// Whether `id` is a grouping element (MathML Core 2.1: `a`, `maction`, `math`, `merror`, `mphantom`, `mprescripts`,
    /// `mrow`, `mstyle`, `semantics` and unknown MathML elements).
    fn grouping(&self, id: NodeId) -> bool {
        use Element as E;
        matches!(
            self.get(id).element,
            E::Maction
                | E::Math
                | E::Merror
                | E::Mphantom
                | E::Mprescripts
                | E::Mrow
                | E::Mstyle
                | E::Semantics
                | E::Unknown
        )
    }

    /// Whether `id` is space-like (3.2.5.1): `mtext`, `mspace`, or a grouping element or `mpadded` all of whose in-flow children
    /// are.
    pub fn space_like(&self, id: NodeId) -> bool {
        match self.get(id).element {
            Element::Mtext | Element::Mspace => true,
            Element::Mpadded => self.in_flow(id).iter().all(|&c| self.space_like(c)),
            _ if self.grouping(id) => self.in_flow(id).iter().all(|&c| self.space_like(c)),
            _ => false,
        }
    }

    /// The core operator of `id` (3.2.4.1) when it is an embellished operator: an `mo`; a scripted element or `mfrac` whose
    /// first in-flow child is one; a grouping element or `mpadded` whose in-flow children are one embellished operator and
    /// space-like elements.
    pub fn core_operator(&self, id: NodeId) -> Option<NodeId> {
        use Element as E;
        match self.get(id).element {
            E::Mo => Some(id),
            E::Msub | E::Msup | E::Msubsup | E::Munder | E::Mover | E::Munderover | E::Mmultiscripts | E::Mfrac => {
                self.in_flow(id).first().and_then(|&c| self.core_operator(c))
            }
            E::Mpadded => self.unique_operator(id),
            _ if self.grouping(id) => self.unique_operator(id),
            _ => None,
        }
    }

    /// The core operator of the one embellished operator among `id`'s in-flow children, the others all space-like.
    fn unique_operator(&self, id: NodeId) -> Option<NodeId> {
        let mut found = None;
        for child in self.in_flow(id) {
            if self.space_like(child) {
                continue;
            }
            match (found, self.core_operator(child)) {
                (None, Some(core)) => found = Some(core),
                _ => return None,
            }
        }
        found
    }

    /// The font size of the core operator `core` of the embellished operator `id` whose style is `style`: the styles of the
    /// elements between them computed down the path (the spacing is in em of the core's font, 3.2.4.2).
    fn core_scale(&self, id: NodeId, core: NodeId, style: &Style) -> f32 {
        let (mut at, mut style) = (id, *style);
        // the path is at most as long as the tree is deep
        for _ in 0..crate::limits::MAX_DEPTH {
            if at == core {
                break;
            }
            let flow = self.in_flow(at);
            let next = flow
                .iter()
                .enumerate()
                .find(|&(_, &c)| self.core_operator(c) == Some(core));
            let Some((index, &child)) = next else {
                break;
            };
            style = self.child_style(&style, at, index, child);
            at = child;
        }
        style.scale
    }

    /// Whether the embellished operator `child` (its core operator `core`), the child at `index` of `parent` in style `style`,
    /// stretches along the block axis (3.3.1.1): it has the stretchy property and its stretch axis is block (3.2.4.1).
    fn stretches_in_block(&self, child: NodeId, core: NodeId, parent: NodeId, index: usize, style: &Style) -> bool {
        !crate::operator::inline_axis(&self.get(core).text)
            && self
                .properties(core, child, Some((parent, index)), style.scale)
                .stretchy
    }

    /// Lays out the in-flow children of `id` in a row (3.3.1.2), stretching its stretchy operators first (3.3.1.1).
    pub fn row(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        self.row_in(id, style, None)
    }

    /// Lays out the in-flow children of `id` in a row (3.3.1.2) with the stretch size constraint `stretch` (3.3.1.1): given one,
    /// the row is an embellished operator and its child that is passes it on, the others laid out without; given none, the
    /// children that are stretchy operators along the block axis are laid out last, stretched to the largest ink ascent and
    /// descent of the others (of themselves at their own size when all are such).
    pub fn row_in(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let children = self.in_flow(id);
        let add_space = self.get(id).element == Element::Math || self.core_operator(id).is_none();
        // the index of each in-flow child among all children (the style sheet's selectors count them all): the same but for the
        // one child `maction` and `semantics` show
        let all = &self.get(id).children;
        let indices: Vec<usize> = if children.len() == all.len() {
            (0..children.len()).collect()
        } else {
            children
                .iter()
                .map(|c| all.iter().position(|p| p == c).unwrap_or(0))
                .collect()
        };
        let styles: Vec<Style> = children
            .iter()
            .zip(&indices)
            .map(|(&child, &index)| self.child_style(style, id, index, child))
            .collect();
        let cores: Vec<Option<NodeId>> = children.iter().map(|&c| self.core_operator(c)).collect();
        let mut boxes: Vec<Option<Laid>> = vec![None; children.len()];
        match stretch {
            Some(constraint) => {
                // this row is an embellished operator: the child whose core operator is the row's gets the constraint
                let own = self.core_operator(id);
                let mut given = false;
                for (k, slot) in boxes.iter_mut().enumerate() {
                    let (Some(&child), Some(child_style), Some(&index), Some(&core)) =
                        (children.get(k), styles.get(k), indices.get(k), cores.get(k))
                    else {
                        continue;
                    };
                    let pass = !given && own.is_some() && core == own;
                    given |= pass;
                    let constraint = pass.then_some(constraint);
                    *slot = Some(self.node_in(child, child_style, Some((id, index)), constraint)?);
                }
            }
            None => self.stretch_children(id, &children, &indices, &styles, &cores, &mut boxes)?,
        }
        let mut laid = Laid::default();
        let mut x = 0.0f32;
        let mut previous_italic = 0.0f32;
        for (k, slot) in boxes.into_iter().enumerate() {
            let (Some(&child), Some(child_style), Some(&index), Some(&core)) =
                (children.get(k), styles.get(k), indices.get(k), cores.get(k))
            else {
                continue;
            };
            let spacing = match core {
                Some(core) if add_space => {
                    let scale = self.core_scale(child, core, child_style);
                    let p = self.properties(core, child, Some((id, index)), scale);
                    Some((p.lspace, p.rspace))
                }
                _ => None,
            };
            let boxed = slot.unwrap_or_default();
            let slanted = core.is_none() && boxed.italic != 0.0;
            if !slanted {
                x += previous_italic;
            }
            if let Some((lspace, _)) = spacing {
                x += lspace;
            }
            laid.ascent = laid.ascent.max(boxed.ascent);
            laid.descent = laid.descent.max(boxed.descent);
            laid.ink_ascent = laid.ink_ascent.max(boxed.ink_ascent);
            laid.ink_descent = laid.ink_descent.max(boxed.ink_descent);
            let width = boxed.width;
            if self.get(child).element == Element::Maligngroup {
                laid.marks.push(x);
            }
            previous_italic = if slanted { boxed.italic } else { 0.0 };
            // a row of one child is that child's box: an accent over it is centred as over the child
            if children.len() == 1 {
                laid.top_accent = boxed.top_accent.map(|a| a + x);
                laid.glyph = boxed.glyph.filter(|_| x == 0.0);
            }
            laid.put(boxed, x, 0.0);
            x += width;
            if let Some((_, rspace)) = spacing {
                x += rspace;
            }
        }
        // the inline size: the last offset with the last child's italic correction (3.3.1.2, min-content: "Increment
        // inline-offset by previous-italic-correction")
        laid.width = x + previous_italic;
        laid.italic = previous_italic;
        Ok(laid)
    }

    /// 3.3.1.1 for a row with no constraint: the children that are not stretchy operators along the block axis laid out first,
    /// then the others stretched to the largest ink ascent and ink descent among them (among the stretchy ones laid out with a
    /// constraint of (0, 0) when there is no other child; that first try is not counted).
    fn stretch_children(
        &mut self,
        id: NodeId,
        children: &[NodeId],
        indices: &[usize],
        styles: &[Style],
        cores: &[Option<NodeId>],
        boxes: &mut [Option<Laid>],
    ) -> Result<(), LayoutError> {
        let stretchy: Vec<bool> = (0..children.len())
            .map(
                |k| match (children.get(k), cores.get(k), indices.get(k), styles.get(k)) {
                    (Some(&child), Some(&Some(core)), Some(&index), Some(child_style)) => {
                        self.stretches_in_block(child, core, id, index, child_style)
                    }
                    _ => false,
                },
            )
            .collect();
        let (mut ascent, mut descent) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for pass in 0..3 {
            let constraint = match pass {
                // the children that do not stretch
                0 => None,
                // only stretchy children: a first try of theirs at their own size gives the target
                1 if ascent.is_finite() => continue,
                1 => Some(Stretch::Block {
                    ascent: 0.0,
                    descent: 0.0,
                }),
                _ if !stretchy.contains(&true) => break,
                _ => Some(Stretch::Block {
                    ascent: if ascent.is_finite() { ascent } else { 0.0 },
                    descent: if descent.is_finite() { descent } else { 0.0 },
                }),
            };
            let (glyphs, stretches) = (self.glyphs, self.stretches);
            for (k, slot) in boxes.iter_mut().enumerate() {
                let (Some(&child), Some(child_style), Some(&index), Some(&stretches_here)) =
                    (children.get(k), styles.get(k), indices.get(k), stretchy.get(k))
                else {
                    continue;
                };
                if stretches_here != (pass > 0) {
                    continue;
                }
                let boxed = self.node_in(child, child_style, Some((id, index)), constraint)?;
                if pass < 2 {
                    ascent = ascent.max(boxed.ink_ascent);
                    descent = descent.max(boxed.ink_descent);
                }
                *slot = Some(boxed);
            }
            if pass == 1 {
                // the first try is laid out again below: its glyphs are not the formula's
                self.glyphs = glyphs;
                self.stretches = stretches;
            }
        }
        Ok(())
    }
}
