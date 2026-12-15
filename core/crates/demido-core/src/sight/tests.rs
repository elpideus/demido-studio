use super::*;

#[test]
fn a_description_is_right_when_it_holds_every_fact_of_its_picture() {
    assert!(right("receipt", "A receipt from CAFFÈ ROMA. TOTALE EUR 5,70."));
    assert!(!right("receipt", "A receipt from a café."));
    assert!(right("bars", "Q1 is 12, Q2 is 18, Q3 is 9, Q4 is 15."));
    assert!(!right("bars", "Q2 is the highest bar."), "the value must be there too");
    assert!(right("table", "Anna, Lecce, 34; Marco, Torino, 27; Lucia, Napoli, 41"));
    assert!(!right("nothing", "anything"));
}

#[test]
fn the_pictures_are_pngs_and_a_lent_part_passes_with_four_and_the_receipt() {
    for (name, bytes, groups) in PICTURES {
        assert!(bytes.starts_with(b"\x89PNG"), "{name}");
        assert!(!groups.is_empty());
    }
    let t = |seen: &[&str]| Trial { right: seen.len() as u32, of: 6, seen: seen.iter().map(|s| s.to_string()).collect(), took_ms: 0 };
    assert!(lent_sees(&t(&["receipt", "bars", "sign", "code"])));
    assert!(!lent_sees(&t(&["bars", "sign", "code", "table", "error"])), "the receipt's total is the one known answer");
    assert!(!lent_sees(&t(&["receipt", "bars"])));
}

#[test]
fn sizes_and_names_read_as_people_read_them() {
    assert_eq!(size(851_251_104), "851 MB");
    assert_eq!(size(1_552_000_000), "1.6 GB");
    assert_eq!(short("google/gemma-3-4b-it"), "gemma-3-4b-it");
}
