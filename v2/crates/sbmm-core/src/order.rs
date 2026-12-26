//! What is drawn over what.
//!
//! The engine draws its layers in the order of its list, the last over the
//! rest. A person who wants one layer over its neighbours orders those layers
//! among themselves and says nothing of any other: so the layers named share
//! out, in the order given, the places those same layers hold now, and every
//! other layer stays where it is.

/// Where each place's layer comes from, for `top_down` — some of `ids`, the
/// one to be drawn over the rest first. `None` when there is nothing to do: fewer
/// than two of them are here, or they are in that order already. A name that is
/// not in the list, or comes twice, is passed over.
pub fn share_out(ids: &[&str], top_down: &[String]) -> Option<Vec<usize>> {
    let mut want: Vec<usize> = Vec::new();
    for id in top_down {
        if let Some(i) = ids.iter().position(|x| x == id) {
            if !want.contains(&i) {
                want.push(i);
            }
        }
    }
    want.reverse();
    let mut places = want.clone();
    places.sort_unstable();
    if want.len() < 2 || places == want {
        return None;
    }
    let mut from: Vec<usize> = (0..ids.len()).collect();
    for (p, w) in places.into_iter().zip(want) {
        from[p] = w;
    }
    Some(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(ids: &[&str], top_down: &[&str]) -> Vec<String> {
        let names: Vec<String> = top_down.iter().map(|s| s.to_string()).collect();
        match share_out(ids, &names) {
            Some(from) => from.iter().map(|&i| ids[i].to_string()).collect(),
            None => ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn the_layers_named_share_out_their_own_places() {
        let list = ["a", "b", "c", "d", "e"];
        // the first named is drawn last, over the others named; what was not named does not move
        assert_eq!(after(&list, &["b", "d"]), ["a", "d", "c", "b", "e"]);
        assert_eq!(after(&list, &["a", "e", "c"]), ["c", "b", "e", "d", "a"]);
        // as it is drawn already: nothing to do
        assert!(share_out(&list, &["e".into(), "b".into()]).is_none());
        // and back, by the order they came in
        let moved = after(&list, &["a", "e", "c"]);
        let moved: Vec<&str> = moved.iter().map(String::as_str).collect();
        assert_eq!(after(&moved, &["e", "c", "a"]), list);
    }

    #[test]
    fn a_name_that_is_not_here_or_comes_twice_is_passed_over() {
        let list = ["a", "b", "c"];
        assert_eq!(after(&list, &["a", "gone", "a", "c"]), ["c", "b", "a"]);
        assert!(share_out(&list, &["b".into(), "gone".into()]).is_none());
        assert!(share_out(&list, &[]).is_none());
    }
}
