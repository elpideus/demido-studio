//! A three-way merge of a file, line by line (DECISIONS I24): a change to the window, carried onto the file as it is now
//! (other changes made since, or a new Demido's own version), both from the version the change started from. Where both
//! changed the same lines differently, the change does not fit: it is set aside, and a model can make it again from
//! the person's words.

use similar::{DiffOp, TextDiff};

/// Where a merged file has both sides of a change it could not settle.
pub const YOURS: &str = "<<<<<<< yours";
pub const BETWEEN: &str = "=======";
pub const THEIRS: &str = ">>>>>>> Demido";

/// One side's change: the lines of the base it replaces (`from..to`), and what it puts there.
#[derive(Clone, Debug, PartialEq)]
struct Hunk {
    from: usize,
    to: usize,
    with: Vec<String>,
}

fn lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_string).collect()
}

fn hunks(base: &[String], side: &[String]) -> Vec<Hunk> {
    let (a, b): (Vec<&str>, Vec<&str>) = (base.iter().map(String::as_str).collect(), side.iter().map(String::as_str).collect());
    let diff = TextDiff::from_slices(&a, &b);
    let mut out: Vec<Hunk> = Vec::new();
    for op in diff.ops() {
        let (from, to, new) = match *op {
            DiffOp::Equal { .. } => continue,
            DiffOp::Delete { old_index, old_len, .. } => (old_index, old_index + old_len, 0..0),
            DiffOp::Insert { old_index, new_index, new_len } => (old_index, old_index, new_index..new_index + new_len),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => (old_index, old_index + old_len, new_index..new_index + new_len),
        };
        let with: Vec<String> = side[new].to_vec();
        // Changes next to each other are one.
        match out.last_mut() {
            Some(last) if last.to == from => {
                last.to = to;
                last.with.extend(with);
            }
            _ => out.push(Hunk { from, to, with }),
        }
    }
    out
}

/// What one side makes of the base's lines `from..to`, given its changes in that span.
fn side_of(base: &[String], hunks: &[&Hunk], from: usize, to: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = from;
    for h in hunks {
        out.extend_from_slice(&base[at..h.from]);
        out.extend(h.with.iter().cloned());
        at = h.to;
    }
    out.extend_from_slice(&base[at..to]);
    out
}

/// The merge, and how many places both sides changed differently.
pub fn merge(base: &str, yours: &str, theirs: &str, theirs_name: &str) -> (String, usize) {
    if yours == theirs {
        return (yours.to_string(), 0);
    }
    if yours == base {
        return (theirs.to_string(), 0);
    }
    if theirs == base {
        return (yours.to_string(), 0);
    }
    let b = lines(base);
    let (mine, other) = (hunks(&b, &lines(yours)), hunks(&b, &lines(theirs)));
    // Both sides' changes in the order of the base, grouped where they touch or overlap.
    let mut all: Vec<(bool, &Hunk)> = mine.iter().map(|h| (true, h)).chain(other.iter().map(|h| (false, h))).collect();
    all.sort_by_key(|(mine, h)| (h.from, h.to, !*mine));
    let mut out: Vec<String> = Vec::new();
    let mut conflicts = 0;
    let mut at = 0;
    let mut i = 0;
    while i < all.len() {
        let (from, mut to) = (all[i].1.from, all[i].1.to);
        let mut group = vec![all[i]];
        let mut j = i + 1;
        // Touching or overlapping: an insertion where the other side changes counts as touching.
        while j < all.len() && (all[j].1.from < to || (all[j].1.from == to && (all[j].1.from == all[j].1.to || group.iter().any(|g| g.1.from == g.1.to && g.1.from == to)))) {
            to = to.max(all[j].1.to);
            group.push(all[j]);
            j += 1;
        }
        out.extend_from_slice(&b[at..from]);
        let ours: Vec<&Hunk> = group.iter().filter(|g| g.0).map(|g| g.1).collect();
        let theirs_h: Vec<&Hunk> = group.iter().filter(|g| !g.0).map(|g| g.1).collect();
        let (a, t) = (side_of(&b, &ours, from, to), side_of(&b, &theirs_h, from, to));
        if ours.is_empty() {
            out.extend(t);
        } else if theirs_h.is_empty() || a == t {
            out.extend(a);
        } else {
            conflicts += 1;
            out.push(format!("{YOURS}\n"));
            out.extend(a.into_iter().map(|l| if l.ends_with('\n') { l } else { format!("{l}\n") }));
            out.push(format!("{BETWEEN}\n"));
            out.extend(t.into_iter().map(|l| if l.ends_with('\n') { l } else { format!("{l}\n") }));
            out.push(format!("{THEIRS} {theirs_name}\n"));
        }
        at = to;
        i = j;
    }
    out.extend_from_slice(&b[at..]);
    (out.concat(), conflicts)
}

/// Whether a file still holds a change left for the person to settle.
pub fn unsettled(text: &str) -> bool {
    text.lines().any(|l| l.starts_with(YOURS) || l.starts_with(THEIRS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_in_different_places_are_both_kept() {
        let base = "a\nb\nc\nd\ne\n";
        let (merged, conflicts) = merge(base, "a\nB\nc\nd\ne\n", "a\nb\nc\nD\ne\nf\n", "0.2.0");
        assert_eq!((merged.as_str(), conflicts), ("a\nB\nc\nD\ne\nf\n", 0));
        // The same change on both sides is one change.
        assert_eq!(merge(base, "a\nX\nc\nd\ne\n", "a\nX\nc\nd\ne\n", "v"), ("a\nX\nc\nd\ne\n".into(), 0));
        // Only one side changed: that side.
        assert_eq!(merge(base, base, "z\n", "v").0, "z\n");
        assert_eq!(merge(base, "y\n", base, "v").0, "y\n");
    }

    #[test]
    fn the_same_lines_changed_differently_are_kept_between_markers() {
        let base = "one\ntwo\nthree\n";
        let (merged, conflicts) = merge(base, "one\nTWO (mine)\nthree\n", "one\nTwo (Demido's)\nthree\n", "0.2.0");
        assert_eq!(conflicts, 1);
        assert_eq!(merged, "one\n<<<<<<< yours\nTWO (mine)\n=======\nTwo (Demido's)\n>>>>>>> Demido 0.2.0\nthree\n");
        assert!(unsettled(&merged) && !unsettled("plain\n"));
        // Both adding at the same place, differently: kept as both.
        let (merged, conflicts) = merge("a\nb\n", "a\nmine\nb\n", "a\ntheirs\nb\n", "v");
        assert_eq!(conflicts, 1, "{merged}");
    }
}
