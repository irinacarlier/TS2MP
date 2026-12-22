const REQUIRED: u8 = 17;
const KITS: [u8; 6] = [9, 10, 12, 13, 14, 15];
const MAX_EP: u8 = 31;

const SUBHOOD_MARKERS: [(&str, &[u8]); 4] = [
    ("_University", &[1]),
    ("_Downtown", &[2]),
    ("_Vacation", &[6]),
    ("_DependentNeighborhood", &[3, 4, 5, 7, 8]),
];

const SHIPPED_HOODS: [(&str, u8); 3] = [("G001", 5), ("F001", 7), ("E001", 8)];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackFilter {
    Keep,
    Drop { packs: Vec<u8>, reason_file: String },
}

// Same rule as the launcher's `sanitize_disabled`, which decides the packs it passes in `-ep:`.
pub fn sanitize_disabled(raw: &[i64]) -> (Vec<u8>, Vec<i64>) {
    let mut kept = Vec::new();
    let mut ignored = Vec::new();
    for &value in raw {
        match u8::try_from(value) {
            Ok(n) if (1..=MAX_EP).contains(&n) && n != REQUIRED && !KITS.contains(&n) => {
                kept.push(n)
            }
            _ => ignored.push(value),
        }
    }
    kept.sort_unstable();
    kept.dedup();
    (kept, ignored)
}

pub fn expected_packs(disabled: &[u8]) -> Vec<u8> {
    (1..=MAX_EP).filter(|n| !disabled.contains(n)).collect()
}

pub fn hood_requirements(top_dir: &str, file_names: &[String]) -> Vec<(Vec<u8>, String)> {
    let shipped = SHIPPED_HOODS
        .iter()
        .filter(|(dir, _)| top_dir.eq_ignore_ascii_case(dir))
        .map(|&(_, pack)| (vec![pack], top_dir.to_string()));
    let subhoods = file_names.iter().filter_map(|path| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        SUBHOOD_MARKERS
            .iter()
            .find(|(marker, _)| has_numbered_marker(name, marker))
            .map(|&(_, packs)| (packs.to_vec(), name.to_string()))
    });
    shipped.chain(subhoods).collect()
}

pub fn filter_hood(top_dir: &str, file_names: &[String], disabled: &[u8]) -> PackFilter {
    hood_requirements(top_dir, file_names)
        .into_iter()
        .find(|(packs, _)| packs.iter().any(|p| disabled.contains(p)))
        .map_or(PackFilter::Keep, |(packs, reason_file)| PackFilter::Drop {
            packs,
            reason_file,
        })
}

fn has_numbered_marker(name: &str, marker: &str) -> bool {
    name.match_indices(marker).any(|(at, _)| {
        matches!(
            name.as_bytes()[at + marker.len()..],
            [a, b, c, b'.', ..] if [a, b, c].iter().all(u8::is_ascii_digit)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_drops_17_kits_out_of_range_duplicates() {
        assert_eq!(
            sanitize_disabled(&[4, 17, 0, 32, 1, 4, 9, 15]),
            (vec![1, 4], vec![17, 0, 32, 9, 15])
        );
    }

    #[test]
    fn expected_with_nothing_disabled_is_1_to_31() {
        assert_eq!(expected_packs(&[]), (1..=31).collect::<Vec<u8>>());
    }

    #[test]
    fn expected_removes_disabled() {
        let e = expected_packs(&[1, 4]);
        assert!(!e.contains(&1) && !e.contains(&4) && e.contains(&17) && e.len() == 29);
    }

    #[test]
    fn university_needs_pack_1() {
        let f = vec!["N001_University001.package".to_string()];
        assert_eq!(
            hood_requirements("N001", &f),
            vec![(vec![1], "N001_University001.package".into())]
        );
    }

    #[test]
    fn downtown_vacation_dependent_suburb() {
        let f = |n: &str| vec![n.to_string()];
        assert_eq!(
            hood_requirements("N001", &f("N001_Downtown001.png"))[0].0,
            vec![2]
        );
        assert_eq!(
            hood_requirements("N001", &f("N001_Vacation002.package"))[0].0,
            vec![6]
        );
        assert_eq!(
            hood_requirements("N001", &f("N001_DependentNeighborhood001.package"))[0].0,
            vec![3, 4, 5, 7, 8]
        );
        assert!(hood_requirements("N001", &f("N001_Suburb001.package")).is_empty());
    }

    #[test]
    fn shipped_hoods_need_their_pack() {
        assert_eq!(hood_requirements("G001", &[])[0].0, vec![5]);
        assert_eq!(hood_requirements("F001", &[])[0].0, vec![7]);
        assert_eq!(hood_requirements("E001", &[])[0].0, vec![8]);
    }

    #[test]
    fn filter_drops_whole_hood_if_any_candidate_disabled() {
        let f = vec!["N001_DependentNeighborhood001.package".to_string()];
        assert!(matches!(
            filter_hood("N001", &f, &[4]),
            PackFilter::Drop { .. }
        ));
        assert_eq!(filter_hood("N001", &f, &[1]), PackFilter::Keep);
    }

    #[test]
    fn unknown_names_are_kept() {
        assert_eq!(
            filter_hood("N004", &["N004_Something.package".into()], &[1, 2, 3]),
            PackFilter::Keep
        );
    }

    #[test]
    fn file_names_may_carry_folders() {
        let f = vec![
            "Lots\\N001_University001.package".to_string(),
            "a/N001_Downtown001.png".into(),
        ];
        assert_eq!(
            hood_requirements("N001", &f),
            vec![
                (vec![1], "N001_University001.package".into()),
                (vec![2], "N001_Downtown001.png".into()),
            ]
        );
    }

    #[test]
    fn markers_need_three_digits_and_a_dot() {
        let f: Vec<String> = [
            "N001_University.package",
            "N001_University01.package",
            "N001_University0001.package",
            "N001_University001",
            "N001_UniversityÉté.package",
        ]
        .map(String::from)
        .to_vec();
        assert!(hood_requirements("N001", &f).is_empty());
    }

    #[test]
    fn shipped_hood_names_ignore_case_and_are_exact() {
        assert_eq!(
            hood_requirements("g001", &[]),
            vec![(vec![5], "g001".into())]
        );
        assert!(hood_requirements("G0010", &[]).is_empty());
    }

    #[test]
    fn filter_drop_reports_candidates_and_cause() {
        let f = vec!["N001_DependentNeighborhood001.package".to_string()];
        assert_eq!(
            filter_hood("N001", &f, &[4]),
            PackFilter::Drop {
                packs: vec![3, 4, 5, 7, 8],
                reason_file: "N001_DependentNeighborhood001.package".into(),
            }
        );
    }
}
