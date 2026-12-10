//! Stars: which drives and graphics cards the Drives and Graphics tiles show
//! (round 11). Each drive and card in its card has a star; the tile shows the
//! starred ones on the PC, taking turns every 5 s when there are several.
//! With no star saved (or none of the starred ones on the PC) the tile shows
//! the default: the drive Windows runs from, the card with the most video
//! memory. The last star shown cannot be taken away, so the tile always shows
//! at least one. Plain code, unit tested on any machine.

use pulse_platform::CardChoice;
use pulse_readings::{Drive, Gpu};

/// The drives the Drives tile shows in turn, in the order of the list: the
/// starred ones on the PC, else the default drive. Empty only with no drive.
pub fn shown_drives<'a>(
    drives: &'a [Drive],
    stars: &[String],
    system: Option<&str>,
) -> Vec<&'a Drive> {
    let starred: Vec<&Drive> = drives
        .iter()
        .filter(|d| stars.iter().any(|s| s.eq_ignore_ascii_case(&d.name)))
        .collect();
    if starred.is_empty() {
        pulse_readings::favorite_drive(drives, None, system)
            .into_iter()
            .collect()
    } else {
        starred
    }
}

/// How a card is saved: its name and which of that name it is.
pub fn card_id(gpus: &[Gpu], index: usize) -> Option<CardChoice> {
    let g = gpus.get(index)?;
    Some(CardChoice {
        name: g.name.clone(),
        nth: u32::try_from(pulse_readings::gpu_ordinal(gpus, index)).unwrap_or(0),
    })
}

/// The cards the panel shows (their places in `gpus`): every card that
/// Settings has not switched off ("Graphics cards", Show). A card switched
/// off leaves the tile, its turns and the Graphics card. At least one card
/// always stays: should every card on the PC be switched off (a card that
/// was shown went away), they all show.
pub fn visible_cards(gpus: &[Gpu], hidden: &[CardChoice]) -> Vec<usize> {
    let on: Vec<usize> = (0..gpus.len())
        .filter(|&i| card_id(gpus, i).is_none_or(|id| !hidden.contains(&id)))
        .collect();
    if on.is_empty() {
        (0..gpus.len()).collect()
    } else {
        on
    }
}

/// The cards the Graphics tile shows in turn, in the reader's order, among
/// the visible ones (see [`visible_cards`]): a lone card always; else the
/// starred ones, else the default card.
pub fn shown_cards<'a>(
    gpus: &'a [Gpu],
    stars: &[CardChoice],
    hidden: &[CardChoice],
) -> Vec<&'a Gpu> {
    let visible = visible_cards(gpus, hidden);
    let starred: Vec<&Gpu> = visible
        .iter()
        .copied()
        .filter(|&i| card_id(gpus, i).is_some_and(|id| stars.contains(&id)))
        .map(|i| &gpus[i])
        .collect();
    if starred.is_empty() {
        let pool: Vec<Gpu> = visible.iter().map(|&i| gpus[i].clone()).collect();
        // The default among the visible cards, found by its place.
        pulse_readings::favorite_gpu(&pool, None)
            .and_then(|f| pool.iter().position(|g| std::ptr::eq(g, f)))
            .map(|p| &gpus[visible[p]])
            .into_iter()
            .collect()
    } else {
        starred
    }
}

/// A card's Show switch in Settings was clicked (its place in `gpus`): the
/// saved list of switched-off cards after it, or `None` when the click
/// changes nothing (the card is the last one shown). Switched-off cards that
/// are away stay saved.
pub fn toggle_hidden(gpus: &[Gpu], hidden: &[CardChoice], index: usize) -> Option<Vec<CardChoice>> {
    let id = card_id(gpus, index)?;
    let visible = visible_cards(gpus, hidden);
    let shown = visible.contains(&index) && !hidden.contains(&id);
    if shown {
        if visible.len() <= 1 {
            return None;
        }
        let mut out = hidden.to_vec();
        out.push(id);
        Some(out)
    } else {
        Some(hidden.iter().filter(|h| **h != id).cloned().collect())
    }
}

/// A star was clicked: the saved stars after it, or `None` when the click
/// changes nothing (the item is the last one shown). `shown` is what the
/// tile shows now (its default included), `id` the clicked item and `same`
/// tells two saved items apart. Starring an item adds it to what the tile
/// shows (the default too, which becomes a saved star); unstarring removes
/// it. Stars of items that are away are kept.
pub fn toggle<T: Clone>(
    saved: &[T],
    shown: &[T],
    id: &T,
    same: impl Fn(&T, &T) -> bool,
) -> Option<Vec<T>> {
    let on = shown.iter().any(|s| same(s, id));
    if on && shown.len() <= 1 {
        return None;
    }
    let mut out: Vec<T> = saved.to_vec();
    for s in shown {
        if !out.iter().any(|o| same(o, s)) {
            out.push(s.clone());
        }
    }
    if on {
        out.retain(|o| !same(o, id));
    } else {
        out.push(id.clone());
    }
    Some(out)
}

/// Two drive names are the same drive whatever their case ("c:" is "C:").
/// Takes `&String` to be [`toggle`]'s `same` for a list of names.
#[allow(clippy::ptr_arg)]
pub fn same_drive(a: &String, b: &String) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The item a tile shows at turn `at` among `count` (the list may have
/// shrunk since the turn was taken).
pub fn turn_index(at: usize, count: usize) -> usize {
    if count == 0 { 0 } else { at % count }
}

/// The next turn: the next item, back to the first after the last; with one
/// item (or none) the tile stays put.
pub fn next_turn(at: usize, count: usize) -> usize {
    if count < 2 {
        0
    } else {
        (turn_index(at, count) + 1) % count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(name: &str) -> Drive {
        Drive {
            name: name.into(),
            label: None,
            free: 10,
            total: 100,
            read_bps: 0,
            write_bps: 0,
        }
    }

    fn card(name: &str, mem_gb: u64) -> Gpu {
        Gpu {
            luid: mem_gb,
            name: name.into(),
            busy_pct: Some(5.0),
            lead: None,
            mem_used: Some(1 << 30),
            mem_total: Some(mem_gb << 30),
        }
    }

    fn names(list: &[&Drive]) -> Vec<String> {
        list.iter().map(|d| d.name.clone()).collect()
    }

    fn ids(list: &[&Gpu]) -> Vec<String> {
        list.iter().map(|g| g.name.clone()).collect()
    }

    #[test]
    fn no_star_shows_the_system_drive_and_stars_show_in_list_order() {
        let d = [drive("C:"), drive("D:"), drive("E:")];
        assert_eq!(names(&shown_drives(&d, &[], Some("D:"))), ["D:"]);
        assert_eq!(names(&shown_drives(&d, &[], None)), ["C:"]);
        let stars = ["e:".to_owned(), "C:".to_owned()];
        assert_eq!(names(&shown_drives(&d, &stars, Some("D:"))), ["C:", "E:"]);
        // Starred drives that are away: the default until one comes back.
        let away = ["X:".to_owned()];
        assert_eq!(names(&shown_drives(&d, &away, Some("C:"))), ["C:"]);
        assert!(shown_drives(&[], &away, Some("C:")).is_empty());
    }

    #[test]
    fn no_star_shows_the_card_with_the_most_memory_and_a_lone_card_always() {
        let g = [card("Built-in", 1), card("Big", 16), card("Big", 16)];
        assert_eq!(ids(&shown_cards(&g, &[], &[])), ["Big"]);
        let both = [
            CardChoice {
                name: "Big".into(),
                nth: 1,
            },
            CardChoice {
                name: "Built-in".into(),
                nth: 0,
            },
        ];
        let shown = shown_cards(&g, &both, &[]);
        assert_eq!(ids(&shown), ["Built-in", "Big"]);
        // The second card of that name, not the first.
        assert_eq!(shown[1].luid, g[2].luid);
        assert!(std::ptr::eq(shown[1], &g[2]));
        // A lone card shows whatever is saved.
        let one = [card("Only", 8)];
        let other = [CardChoice {
            name: "Gone".into(),
            nth: 0,
        }];
        assert_eq!(ids(&shown_cards(&one, &other, &[])), ["Only"]);
        assert!(shown_cards(&[], &other, &[]).is_empty());
        assert_eq!(
            card_id(&g, 2),
            Some(CardChoice {
                name: "Big".into(),
                nth: 1
            })
        );
        assert_eq!(card_id(&g, 3), None);
    }

    #[test]
    fn a_card_switched_off_leaves_the_tile_and_one_always_stays() {
        let id = |n: &str, nth: u32| CardChoice {
            name: n.into(),
            nth,
        };
        let g = [card("Built-in", 1), card("RX", 16)];
        // Nothing switched off: both visible, the big card on the tile.
        assert_eq!(visible_cards(&g, &[]), [0, 1]);
        assert_eq!(ids(&shown_cards(&g, &[], &[])), ["RX"]);
        // The big card off: the built-in one is the default and the only one.
        let off = [id("RX", 0)];
        assert_eq!(visible_cards(&g, &off), [0]);
        assert_eq!(ids(&shown_cards(&g, &[], &off)), ["Built-in"]);
        // A star on a card that is off does not show it.
        assert_eq!(
            ids(&shown_cards(&g, &[id("RX", 0), id("Built-in", 0)], &off)),
            ["Built-in"]
        );
        // Switching off: the last shown card cannot go.
        assert_eq!(toggle_hidden(&g, &[], 0), Some(vec![id("Built-in", 0)]));
        assert_eq!(toggle_hidden(&g, &off, 0), None);
        // Switching on again takes it off the list, and away cards stay.
        let away = [id("Gone", 0), id("RX", 0)];
        assert_eq!(toggle_hidden(&g, &away, 1), Some(vec![id("Gone", 0)]));
        assert_eq!(toggle_hidden(&g, &away, 5), None);
        // Every card on the PC off (one went away): all of them show again,
        // and any switch puts that card back.
        let all = [id("RX", 0), id("Built-in", 0)];
        assert_eq!(visible_cards(&g, &all), [0, 1]);
        assert_eq!(toggle_hidden(&g, &all, 1), Some(vec![id("Built-in", 0)]));
        // Two cards of one name are told apart by their order.
        let twins = [card("Twin", 8), card("Twin", 8)];
        assert_eq!(visible_cards(&twins, &[id("Twin", 1)]), [0]);
        assert!(std::ptr::eq(
            shown_cards(&twins, &[], &[id("Twin", 0)])[0],
            &twins[1]
        ));
    }

    #[test]
    fn several_drives_can_be_starred_and_the_last_star_stays() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
        // The default (C:) shown, nothing saved: starring D: keeps C: too.
        let after = toggle(&[], &s(&["C:"]), &"D:".to_owned(), same_drive).unwrap();
        assert_eq!(after, s(&["C:", "D:"]));
        // Unstarring one of two leaves the other.
        let after = toggle(&after, &s(&["C:", "D:"]), &"c:".to_owned(), same_drive).unwrap();
        assert_eq!(after, s(&["D:"]));
        // The last one shown cannot be unstarred: nothing changes.
        assert_eq!(
            toggle(&after, &s(&["D:"]), &"D:".to_owned(), same_drive),
            None
        );
        // The default alone cannot be unstarred either.
        assert_eq!(toggle(&[], &s(&["C:"]), &"C:".to_owned(), same_drive), None);
        // A starred drive that is away stays saved through other clicks.
        let after = toggle(&s(&["X:", "D:"]), &s(&["D:"]), &"E:".to_owned(), same_drive).unwrap();
        assert_eq!(after, s(&["X:", "D:", "E:"]));
        let after = toggle(&after, &s(&["D:", "E:"]), &"D:".to_owned(), same_drive).unwrap();
        assert_eq!(after, s(&["X:", "E:"]));
        // Only stars of away drives saved: the default is what shows, and a
        // new star keeps it.
        let after = toggle(&s(&["X:"]), &s(&["C:"]), &"D:".to_owned(), same_drive).unwrap();
        assert_eq!(after, s(&["X:", "C:", "D:"]));
    }

    #[test]
    fn several_cards_can_be_starred_and_the_last_star_stays() {
        let id = |n: &str, nth: u32| CardChoice {
            name: n.into(),
            nth,
        };
        let same = |a: &CardChoice, b: &CardChoice| a == b;
        let after = toggle(&[], &[id("RX", 0)], &id("iGPU", 0), same).unwrap();
        assert_eq!(after, [id("RX", 0), id("iGPU", 0)]);
        // Two cards of one name are two stars.
        let after = toggle(&after, &after.clone(), &id("RX", 1), same).unwrap();
        assert_eq!(after, [id("RX", 0), id("iGPU", 0), id("RX", 1)]);
        let after = toggle(&after, &after.clone(), &id("RX", 0), same).unwrap();
        assert_eq!(after, [id("iGPU", 0), id("RX", 1)]);
        assert_eq!(
            toggle(&[id("RX", 1)], &[id("RX", 1)], &id("RX", 1), same),
            None
        );
    }

    #[test]
    fn the_tiles_take_turns_through_every_starred_item_and_start_over() {
        // Three starred: 0, 1, 2, then the first again.
        let mut at = 0;
        let mut seen = Vec::new();
        for _ in 0..7 {
            seen.push(turn_index(at, 3));
            at = next_turn(at, 3);
        }
        assert_eq!(seen, [0, 1, 2, 0, 1, 2, 0]);
        // One item (or none): no turns, always the first.
        assert_eq!(next_turn(0, 1), 0);
        assert_eq!(next_turn(5, 1), 0);
        assert_eq!(next_turn(3, 0), 0);
        assert_eq!(turn_index(4, 0), 0);
        // A star taken away while the tile showed the last item: the turn
        // stays in range, and the next one goes on from there.
        assert_eq!(turn_index(2, 2), 0);
        assert_eq!(next_turn(2, 2), 1);
    }
}
