//! Swiss German and Swiss Italian write a decimal point. A
//! test program of its own: the region is one for the whole app.

use cad_words::{Language, Shown, in_language, set_region};

#[test]
fn a_swiss_region_writes_a_point() {
    let shown = |l| in_language(l, || Shown::new("1.5").to_string());
    for swiss in ["de-CH", "it_CH.UTF-8", "en-CH", "de-Latn-LI"] {
        set_region(swiss);
        assert_eq!(shown(Language::De), "1.5", "{swiss}");
        assert_eq!(shown(Language::It), "1.5", "{swiss}");
        assert_eq!(shown(Language::Fr), "1,5", "Swiss French writes a comma");
    }
    for other in ["de-DE", "it-IT", "en_AU", "C", ""] {
        set_region(other);
        assert_eq!(shown(Language::De), "1,5", "{other}");
        assert_eq!(shown(Language::It), "1,5", "{other}");
    }
}
