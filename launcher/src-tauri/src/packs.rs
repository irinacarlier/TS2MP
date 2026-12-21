use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Pack {
    pub number: u8,
    pub folder: &'static str,
    /// Same order as LANGUAGES.
    pub names: [&'static str; 4],
    /// Stuff packs: always on, never shown, a server cannot turn them off.
    pub kit: bool,
}

/// Order of `Pack::names`.
pub const LANGUAGES: [&str; 4] = ["fr", "en", "es", "de"];

pub const REQUIRED: u8 = 17;
const MAX_EP: u8 = 31;

// Only 17 is verified in game (2026-12-21: -ep:17 shows Mansion & Garden, other
// packs report as uninstalled; leaving 17 out crashes with a Runtime Error).
// The other numbers are a hypothesis until tested in game.
pub const PACKS: &[Pack] = &[
    Pack {
        number: 1,
        folder: "EP1",
        names: ["Académie", "University", "Universitarios", "Wilde Campus-Jahre"],
        kit: false,
    },
    Pack {
        number: 2,
        folder: "EP2",
        names: ["Nuits de folie", "Nightlife", "Noctámbulos", "Nightlife"],
        kit: false,
    },
    Pack {
        number: 3,
        folder: "EP3",
        names: ["La Bourse ou la vie", "Open for Business", "Abren Negocios", "Open for Business"],
        kit: false,
    },
    Pack {
        number: 4,
        folder: "EP4",
        names: ["Animaux & Cie", "Pets", "Mascotas", "Haustiere"],
        kit: false,
    },
    Pack {
        number: 5,
        folder: "EP5",
        names: ["Au fil des saisons", "Seasons", "Y las Cuatro Estaciones", "Vier Jahreszeiten"],
        kit: false,
    },
    Pack {
        number: 6,
        folder: "EP6",
        names: ["Bon voyage", "Bon Voyage", "Bon Voyage", "Gute Reise"],
        kit: false,
    },
    Pack {
        number: 7,
        folder: "EP7",
        names: ["Quartier libre", "FreeTime", "Y sus Hobbies", "Freizeit-Spaß"],
        kit: false,
    },
    Pack {
        number: 8,
        folder: "EP8",
        names: ["La vie en appartement", "Apartment Life", "Comparten Piso", "Apartment-Leben"],
        kit: false,
    },
    Pack {
        number: 9,
        folder: "SP1",
        names: ["Fun en famille Kit", "Family Fun Stuff", "Family Fun Stuff", "Family Fun Stuff"],
        kit: true,
    },
    Pack {
        number: 10,
        folder: "SP2",
        names: ["Glamour Kit", "Glamour Life Stuff", "Glamour Life Stuff", "Glamour Life Stuff"],
        kit: true,
    },
    Pack {
        number: 12,
        folder: "SP4",
        names: ["H&M Fashion Kit", "H&M Fashion Stuff", "H&M Fashion Stuff", "H&M Fashion Stuff"],
        kit: true,
    },
    Pack {
        number: 13,
        folder: "SP5",
        names: ["Ados Style Kit", "Teen Style Stuff", "Teen Style Stuff", "Teen Style Stuff"],
        kit: true,
    },
    Pack {
        number: 14,
        folder: "SP6",
        names: [
            "Cuisine & salle de bains Design Kit",
            "Kitchen & Bath Interior Design Stuff",
            "Kitchen & Bath Interior Design Stuff",
            "Kitchen & Bath Interior Design Stuff",
        ],
        kit: true,
    },
    Pack {
        number: 15,
        folder: "SP7",
        names: ["IKEA Home Kit", "IKEA Home Stuff", "IKEA Home Stuff", "IKEA Home Stuff"],
        kit: true,
    },
    Pack {
        number: 17,
        folder: "EP9",
        names: [
            "Demeures de rêve Kit",
            "Mansion & Garden Stuff",
            "Mansion & Garden Stuff",
            "Mansion & Garden Stuff",
        ],
        kit: true,
    },
];

pub fn is_kit(number: u8) -> bool {
    PACKS.iter().any(|p| p.number == number && p.kit)
}

pub fn ep_arg(disabled: &[u8]) -> String {
    let kept: Vec<String> = (1..=MAX_EP)
        .filter(|n| *n == REQUIRED || is_kit(*n) || !disabled.contains(n))
        .map(|n| n.to_string())
        .collect();
    format!("-ep:{}", kept.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(arg: &str) -> Vec<u8> {
        arg.strip_prefix("-ep:").expect("prefix").split(',').map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn ep_arg_with_nothing_disabled_lists_1_to_31() {
        assert_eq!(
            ep_arg(&[]),
            format!("-ep:{}", (1..=31).map(|n: u8| n.to_string()).collect::<Vec<_>>().join(","))
        );
    }

    #[test]
    fn ep_arg_removes_disabled_packs() {
        let got = list(&ep_arg(&[1, 4]));
        assert!(!got.contains(&1) && !got.contains(&4));
        for n in (2..=31).filter(|n| *n != 4) {
            assert!(got.contains(&n), "missing {n}");
        }
    }

    #[test]
    fn ep_arg_never_drops_17_and_ignores_out_of_range() {
        assert_eq!(ep_arg(&[17, 0, 32, 200]), ep_arg(&[]));
    }

    #[test]
    fn ep_arg_never_drops_kits() {
        assert_eq!(ep_arg(&[9, 10, 12, 13, 14, 15]), ep_arg(&[]));
        assert!(is_kit(9) && is_kit(REQUIRED) && !is_kit(8) && !is_kit(31));
    }

    #[test]
    fn packs_table_matches_doc() {
        assert_eq!(PACKS.len(), 15);
        let mut numbers: Vec<u8> = PACKS.iter().map(|p| p.number).collect();
        numbers.sort();
        numbers.dedup();
        assert_eq!(numbers.len(), PACKS.len());
        assert!(numbers.contains(&REQUIRED));
        assert!(numbers.iter().all(|n| (1..=MAX_EP).contains(n)));
    }
}
