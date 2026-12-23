//! FML → intentions: what `FMLTranslator` makes of the 16 files of `tests/fml/`.

#[path = "common/files.rs"]
mod files;

use std::fs;
use std::path::PathBuf;

use greta_core::fml::{
    Body, BoundaryKind, FmlError, Intention, SpeechPart, parse, parse_with_bml, root,
};
use greta_core::mode::{Mode, Reaction};
use greta_core::signals::Modality;
use greta_core::time::TimeRef;

fn test_fml(file: &str) -> Vec<Intention> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fml")
        .join(file);
    let xml = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    parse(&xml).unwrap_or_else(|e| panic!("{file}: {e:?}"))
}

fn sync(target: &str, offset: f64) -> TimeRef {
    TimeRef::Sync {
        target: target.to_string(),
        offset,
    }
}

fn text(s: &str) -> SpeechPart {
    SpeechPart::Text(s.to_string())
}

fn mark(s: &str) -> SpeechPart {
    SpeechPart::Mark(s.to_string())
}

fn speech_of(intention: &Intention) -> &greta_core::fml::Speech {
    match &intention.body {
        Body::Speech(speech) => speech,
        other => panic!("{} is not a speech: {other:?}", intention.id),
    }
}

#[test]
fn test_01_order() {
    let intentions = test_fml("01-salutation.xml");
    let ids: Vec<&str> = intentions.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s1b", "p1"]);

    let speech = &intentions[0];
    assert_eq!(
        (speech.name.as_str(), speech.kind.as_str()),
        ("speech", "speech")
    );
    assert_eq!(speech.start, TimeRef::Value(0.0));
    assert_eq!(speech.end, TimeRef::Unset);
    assert_eq!(speech.importance, 0.5);

    let boundary = &intentions[1];
    assert_eq!(
        (boundary.name.as_str(), boundary.kind.as_str()),
        ("boundary", "LL")
    );
    assert_eq!(boundary.start, sync("s1:tm4", 0.0));
    assert_eq!(boundary.end, sync("s1:tm4", 0.5));
    assert_eq!(boundary.importance, 0.5);
    assert_eq!(
        boundary.body,
        Body::Boundary {
            kind: BoundaryKind::LL,
            speech: "s1".to_string()
        }
    );

    let greet = &intentions[2];
    assert_eq!(
        (greet.name.as_str(), greet.kind.as_str()),
        ("performative", "greet")
    );
    assert_eq!(greet.importance, 1.0);
    assert_eq!(greet.start, sync("s1:tm1", 0.0));
    assert_eq!(greet.end, sync("s1:tm3", 0.0));
    assert_eq!(greet.target, None);
    assert_eq!(greet.body, Body::Basic);
}

#[test]
fn test_01_speech_parts() {
    let intentions = test_fml("01-salutation.xml");
    let speech = speech_of(&intentions[0]);
    assert_eq!(speech.id, "s1");
    assert_eq!(speech.language, "english");
    assert_eq!(
        speech.parts,
        [
            text(" "),
            mark("tm1"),
            text("Hello, "),
            mark("tm2"),
            text("my name is Camille. "),
            mark("tm3"),
            text("Welcome! "),
            mark("tm4"),
            SpeechPart::Boundary {
                id: "s1b".to_string(),
                duration: 0.5
            },
            text(" "),
        ]
    );
}

#[test]
fn test_03_deictic_is_one_intention_with_empty_target() {
    let intentions = test_fml("03-geste-pointage.xml");
    let deictics: Vec<&Intention> = intentions.iter().filter(|i| i.name == "deictic").collect();
    assert_eq!(deictics.len(), 1);
    assert_eq!(deictics[0].id, "d1");
    assert_eq!(deictics[0].kind, "youpoint");
    assert_eq!(deictics[0].target.as_deref(), Some(""));
}

#[test]
fn test_10_laugh() {
    let intentions = test_fml("10-rire.xml");
    assert_eq!(intentions.len(), 1);
    let laugh = &intentions[0];
    assert_eq!(
        (laugh.id.as_str(), laugh.name.as_str(), laugh.kind.as_str()),
        ("l1", "laugh", "laugh")
    );
    assert_eq!(laugh.start, TimeRef::Value(0.0));
    assert_eq!(laugh.end, TimeRef::Value(3.0));
    assert_eq!(laugh.importance, 0.5);
    assert_eq!(laugh.body, Body::Laugh { intensity: 0.8 });
}

#[test]
fn test_12_two_speeches() {
    let intentions = test_fml("12-deux-phrases.xml");
    let ids: Vec<&str> = intentions.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s1b", "s2", "s2b"]);
    assert_eq!(intentions[2].start, sync("s1:end", 0.3));
    assert_eq!(intentions[3].start, sync("s2:tm2", 0.0));
    assert_eq!(
        intentions[3].body,
        Body::Boundary {
            kind: BoundaryKind::LL,
            speech: "s2".to_string()
        }
    );
}

/// The functions that the 16 test files use.
#[test]
fn the_functions_of_the_test_files_are_read() {
    let expected: [(&str, &[(&str, &str)]); 16] = [
        ("01-salutation.xml", &[("performative", "greet")]),
        ("02-phrase-neutre.xml", &[]),
        ("03-geste-pointage.xml", &[("deictic", "youpoint")]),
        ("04-geste-battement.xml", &[("beat", "pos")]),
        ("05-geste-iconique.xml", &[("iconic", "byebye")]),
        ("06-emotion-joie.xml", &[("emotion", "joyStrong")]),
        ("07-emotion-tristesse.xml", &[("emotion", "sadness")]),
        ("08-emotion-surprise.xml", &[("emotion", "surprise")]),
        ("09-emotion-colere.xml", &[("emotion", "small_anger")]),
        ("10-rire.xml", &[("laugh", "laugh")]),
        ("11-phrase-longue.xml", &[("beat", "pos")]),
        ("12-deux-phrases.xml", &[]),
        ("13-accents-fr.xml", &[]),
        ("14-chiffres-sigles.xml", &[]),
        ("15-regard.xml", &[("performative", "lookleft")]),
        ("16-hochement.xml", &[("performative", "trigger-head_nod")]),
    ];
    for (file, functions) in expected {
        let intentions = test_fml(file);
        let found: Vec<(&str, &str)> = intentions
            .iter()
            .filter(|i| i.name != "speech" && i.name != "boundary")
            .map(|i| (i.name.as_str(), i.kind.as_str()))
            .collect();
        assert_eq!(found, functions, "{file}");
        let speeches = intentions.iter().filter(|i| i.name == "speech").count();
        let boundaries = intentions.iter().filter(|i| i.kind == "LL").count();
        assert_eq!(boundaries, speeches, "{file}: one LL boundary per speech");
    }
}

#[test]
fn emotion_reads_its_intensity_with_default_one() {
    let intentions = test_fml("07-emotion-tristesse.xml");
    let sadness = intentions.iter().find(|i| i.id == "e1").unwrap();
    assert_eq!(sadness.body, Body::Emotion { intensity: 1.0 });
    assert_eq!(sadness.importance, 1.0);
}

/// `FMLTranslator.java:139-144`: as an emotion, without a regulation.
#[test]
fn certainty_reads_its_intensity_with_default_one() {
    let xml = r#"<fml-apml><fml><certainty id="c1" type="uncertain" intensity="0.4" start="0" end="1"/>
        <certainty id="c2" start="0" end="1"/></fml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(intentions[0].body, Body::Certainty { intensity: 0.4 });
    assert_eq!(intentions[1].body, Body::Certainty { intensity: 1.0 });
}

#[test]
fn missing_type_is_an_error() {
    let xml = r#"<fml-apml><fml><performative id="p1" start="0" end="1"/></fml></fml-apml>"#;
    assert_eq!(parse(xml), Err(FmlError::MissingType("p1".to_string())));
}

/// Java turns only the "other" functions into `null` without `type`: emotion and deictic keep an empty type.
#[test]
fn deictic_and_emotion_without_type_are_kept() {
    let xml = r#"<fml-apml><fml><deictic id="d1" start="0" end="1"/><emotion id="e1" start="0" end="1"/></fml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(intentions.len(), 2);
    assert_eq!(
        (intentions[0].kind.as_str(), intentions[0].target.as_deref()),
        ("", Some(""))
    );
    assert_eq!(intentions[1].kind, "");
    assert_eq!(intentions[1].body, Body::Emotion { intensity: 1.0 });
}

#[test]
fn element_without_id_is_skipped() {
    let xml = r#"<fml-apml><fml>
        <performative type="greet" start="0" end="1"/>
        <beat id="b1" type="pos" start="0" end="1"/>
    </fml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    let ids: Vec<&str> = intentions.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["b1"]);
    assert_eq!(intentions[0].importance, 0.5);
}

#[test]
fn boundary_without_id_or_start_is_skipped() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>
        <boundary type="LL" start="s1:tm2" end="s1:tm2+0.5"/>
        <boundary type="LL" id="b2" end="s1:tm2+0.5"/>
    </speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    let ids: Vec<&str> = intentions.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["s1"]);
}

#[test]
fn mark_without_id_is_skipped() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm/>Hi<tm id="tm2"/></speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(speech_of(&intentions[0]).parts, [text("Hi"), mark("tm2")]);
}

/// Element names are compared case-insensitively, except `deictic` (`FMLTranslator.java:174`, `equals`).
#[test]
fn names_ignore_case_except_deictic() {
    let xml = r#"<fml-apml><FML>
        <Emotion id="e1" type="joy" start="0" end="1"/>
        <Deictic id="d1" type="youpoint" start="0" end="1"/>
    </FML></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(
        (intentions[0].name.as_str(), &intentions[0].body),
        ("emotion", &Body::Emotion { intensity: 1.0 })
    );
    assert_eq!(
        (intentions[1].name.as_str(), intentions[1].target.as_deref()),
        ("Deictic", None)
    );
}

#[test]
fn speech_defaults() {
    let xml = r#"<fml-apml><bml><speech id="s9">Hi there</speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(intentions.len(), 1);
    assert_eq!(intentions[0].start, TimeRef::Value(0.0));
    assert_eq!(intentions[0].end, TimeRef::Unset);
    let speech = speech_of(&intentions[0]);
    assert_eq!(speech.language, "english");
    assert_eq!(speech.parts, [text("Hi there")]);
}

/// Java's `\s` is ASCII: a no-break space is kept.
#[test]
fn only_ascii_whitespace_collapses() {
    let xml = "<fml-apml><bml><speech id=\"s1\">a \t\r\n b\u{a0}\u{a0}c</speech></bml></fml-apml>";
    let intentions = parse(xml).unwrap();
    assert_eq!(speech_of(&intentions[0]).parts, [text("a b\u{a0}\u{a0}c")]);
}

#[test]
fn boundary_without_end_lasts_its_default() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>
        <boundary type="L" id="b1" start="s1:tm2"/>
        <boundary type="HH" id="b2" start="s1:tm2"/>
    </speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(intentions[1].end, sync("b1:start", 0.3));
    assert_eq!(intentions[2].end, sync("b2:start", 0.5));
    assert_eq!(BoundaryKind::L.default_duration(), 0.3);
    assert_eq!(BoundaryKind::LH.default_duration(), 0.5);
}

/// `Boundary.typeOf` reads an unknown type as `LL`, case ignored.
#[test]
fn boundary_type_is_read_as_java_does() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>
        <boundary type="hl" id="b1" start="s1:tm2" end="s1:tm2+0.5"/>
        <boundary type="XX" id="b2" start="s1:tm2" end="s1:tm2+0.5"/>
    </speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    assert_eq!(intentions[1].kind, "HL");
    assert_eq!(intentions[2].kind, "LL");
}

/// Several boundaries after one mark: each goes right after the mark, so the last read comes first.
#[test]
fn boundaries_follow_the_mark_they_start_at() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>there
        <boundary type="LL" id="b1" start="s1:TM1" end="s1:tm1+0.5"/>
        <boundary type="LL" id="b2" start="s1:tm1" end="s1:tm1+0.5"/>
    </speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    let b = |id: &str| SpeechPart::Boundary {
        id: id.to_string(),
        duration: 0.5,
    };
    assert_eq!(
        speech_of(&intentions[0]).parts,
        [
            mark("tm1"),
            b("b2"),
            b("b1"),
            text("Hi"),
            mark("tm2"),
            text("there ")
        ]
    );
}

/// `Boundary.getDuration()` as when the TTS reads the speech, before any marker has a value: the end's offset when it
/// names `<id>:start`, the difference of offsets when start and end name the same marker, else (or if negative) the
/// type's default.
#[test]
fn boundary_duration_is_read_from_its_references() {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>
        <boundary type="L" id="b1" start="s1:tm2"/>
        <boundary type="LL" id="b2" start="s1:tm2" end="S1:TM2+0.25"/>
        <boundary type="LL" id="b3" start="s1:tm1" end="s1:tm2"/>
        <boundary type="L" id="b4" start="s1:tm2+0.375" end="s1:tm2+0.125"/>
        <boundary type="LL" id="b5" start="s1:tm2" end="2.0"/>
        <boundary type="H" id="b6" start="s1:tm2" end="B6:START+0.125"/>
    </speech></bml></fml-apml>"#;
    let intentions = parse(xml).unwrap();
    let mut durations: Vec<(String, f64)> = speech_of(&intentions[0])
        .parts
        .iter()
        .filter_map(|part| match part {
            SpeechPart::Boundary { id, duration } => Some((id.clone(), *duration)),
            _ => None,
        })
        .collect();
    durations.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = [
        ("b1", 0.3),
        ("b2", 0.25),
        ("b3", 0.5),
        ("b4", 0.3),
        ("b5", 0.5),
        ("b6", 0.125),
    ];
    let expected: Vec<(String, f64)> = expected
        .iter()
        .map(|(id, d)| (id.to_string(), *d))
        .collect();
    assert_eq!(durations, expected);
}

#[test]
fn other_children_are_ignored() {
    let xml = r#"<anything><bml><gesture id="g1"/><SPEECH id="s1">Hi</SPEECH></bml><foo id="x"/></anything>"#;
    let intentions = parse(xml).unwrap();
    let ids: Vec<&str> = intentions.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["s1"]);
}

#[test]
fn malformed_xml_is_an_error() {
    assert!(matches!(parse("<fml-apml><fml>"), Err(FmlError::Xml(_))));
}

#[test]
fn importance_that_is_not_a_number_is_an_error() {
    let xml = r#"<fml-apml><fml><beat id="b1" type="pos" start="0" end="1" importance="high"/></fml></fml-apml>"#;
    assert!(matches!(parse(xml), Err(FmlError::Xml(_))));
}

/// Pitch accents and the rest of `accents.xml` as Greta's own `FMLTranslator` reads them.
#[test]
fn accents_are_intentions_as_in_java() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ssml");
    let intentions = parse(&fs::read_to_string(dir.join("accents.xml")).unwrap()).unwrap();
    let first = |time: &TimeRef| match time {
        TimeRef::Sync { target, offset } => format!("{target} {offset:?}"),
        TimeRef::Value(value) => format!("null {value:?}"),
        TimeRef::Unset => "-".to_string(),
    };
    let ours: Vec<String> = intentions
        .iter()
        .map(|i| {
            let (start, end) = (first(&i.start), first(&i.end));
            format!(
                "{}\t{}\t{}\t{:?}\t{start}\t{end}",
                i.id, i.name, i.kind, i.importance
            )
        })
        .collect();
    let java = fs::read_to_string(dir.join("accents.tsv")).unwrap();
    let java: Vec<&str> = java.lines().skip(1).collect();
    assert_eq!(ours, java);
}

/// Java throws when the start has no `:`, or when the end is a time.
#[test]
fn an_accent_that_java_cannot_place_is_refused() {
    let accent = |times: &str| {
        let xml = format!(
            r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/><pitchaccent id="p1" {times}/></speech></bml></fml-apml>"#
        );
        parse(&xml)
    };
    assert!(accent(r#"start="s1:tm1" end="s1:tm2""#).is_ok());
    for times in [r#"start="tm1""#, r#"start="s1:tm1" end="1.5""#] {
        let refused = accent(times);
        assert!(
            matches!(refused, Err(FmlError::Unsupported(_))),
            "{times}: {refused:?}"
        );
    }
}

/// Every FML document of the repository, but the 6 with a `<!DOCTYPE>`, which Java does not read either.
#[test]
fn the_examples_are_read() {
    let folders = ["bin/Examples", "tests/fml"];
    let files = folders.map(|folder| {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
        files::xml_files(&repo.join(folder))
    });
    let (mut read, mut accented) = (0, 0);
    for path in files.concat() {
        let xml = files::as_sent(&fs::read(&path).unwrap());
        if xml.contains("<!DOCTYPE") {
            continue;
        }
        let intentions = parse(&xml).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        read += 1;
        accented += usize::from(intentions.iter().any(|i| i.name == "pitchaccent"));
    }
    assert_eq!((read, accented), (281, 45));
}

/// Outside the subset the 16 test files use, the core refuses the request instead of guessing.
#[test]
fn unsupported_constructs_are_errors() {
    let speech = |inner: &str| {
        format!(
            r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hi<tm id="tm2"/>{inner}</speech></bml></fml-apml>"#
        )
    };
    let function = |f: &str| format!("<fml-apml><fml>{f}</fml></fml-apml>");
    let cases = [
        speech(r#"<mark name="m1"/>"#),
        speech("<voice>x</voice>"),
        speech(r#"<tm id="tm3" time="0.2"/>"#),
        speech("<emphasis>x</emphasis>"),
        speech("<!-- note -->"),
        speech(r#"<boundary type="LL" id="b1" start="tm2" end="tm2+0.5"/>"#),
        speech(r#"<boundary type="LL" id="b1" start="s1:tm2" duration="400"/>"#),
        r#"<fml-apml><bml><speech id="s1" ref="a.wav">Hi</speech></bml></fml-apml>"#.to_string(),
        function(r#"<world id="w1" start="0" end="1"/>"#),
        function(r#"<ideationalunit id="u1" start="0" end="1"/>"#),
        function(r#"<emotion id="e1" type="joy" regulation="fake" start="0" end="1"/>"#),
        function(r#"<beat id="b1" type="pos" character="Camille" start="0" end="1"/>"#),
        function(r#"<beat id="b1" type="pos" start="after(s1:tm1)" end="1"/>"#),
    ];
    for xml in cases {
        assert!(
            matches!(parse(&xml), Err(FmlError::Unsupported(_))),
            "{xml}: {:?}",
            parse(&xml)
        );
    }
}

#[test]
fn parse_offsets() {
    assert_eq!(TimeRef::parse("s1:tm1"), Ok(sync("s1:tm1", 0.0)));
    assert_eq!(TimeRef::parse("s1:tm4+0.5"), Ok(sync("s1:tm4", 0.5)));
    assert_eq!(TimeRef::parse("s1:end+0.3"), Ok(sync("s1:end", 0.3)));
    assert_eq!(TimeRef::parse("b1:start + 0.5"), Ok(sync("b1:start", 0.5)));
    assert_eq!(TimeRef::parse("s1:tm2-0.2"), Ok(sync("s1:tm2", -0.2)));
    assert_eq!(TimeRef::parse("0.0"), Ok(TimeRef::Value(0.0)));
    assert_eq!(TimeRef::parse("3"), Ok(TimeRef::Value(3.0)));
    for constrained in ["before(s1:tm1)", "after(s1:tm1)", "around(s1:tm1)"] {
        assert!(
            matches!(TimeRef::parse(constrained), Err(FmlError::Unsupported(_))),
            "{constrained}"
        );
    }
}

#[test]
fn root_gives_the_request_id_and_what_is_ignored() {
    let read = root(
        "<fml-apml id=\"r1\" composition=\"Blend\" social_attitude=\"polite\" reaction_duration=\"SHORT\"/>",
    )
    .unwrap();
    assert_eq!(read.id.as_deref(), Some("r1"));
    assert_eq!(
        read.ignored,
        ["social_attitude=\"polite\"", "reaction_duration=\"SHORT\""]
    );
    let read = root("<fml-apml composition=\"replace\"><bml id=\"b1\"/></fml-apml>").unwrap();
    assert_eq!(read.id, None);
    assert_eq!(read.ignored, [""; 0]);
    assert!(matches!(root("<fml-apml>"), Err(FmlError::Xml(_))));
}

/// `CompositionType.interpret` wants the exact name, `ReactionType.interpret` does not; what neither knows is `blend`
/// and no reaction. REPLAN is a plain `replace` (`BodyAnimationBapBlender.java:180-196`), and only `replace` reacts.
#[test]
fn the_root_gives_the_mode() {
    let mode = |attributes: &str| {
        let read = root(&format!("<fml-apml {attributes}/>")).unwrap();
        assert_eq!(read.ignored, [""; 0], "{attributes}");
        read.mode
    };
    let replace = |reaction: &str| {
        mode(&format!(
            "composition=\"replace\" reaction_type=\"{reaction}\""
        ))
    };
    assert_eq!(mode(""), Mode::Blend);
    assert_eq!(mode("composition=\"blend\""), Mode::Blend);
    assert_eq!(mode("composition=\"REPLACE\""), Mode::Blend);
    assert_eq!(mode("composition=\"append\""), Mode::Append);
    assert_eq!(
        mode("composition=\"append\" reaction_type=\"HALT\""),
        Mode::Append
    );
    assert_eq!(mode("reaction_type=\"HALT\""), Mode::Blend);
    assert_eq!(
        mode("composition=\"replace\""),
        Mode::Replace(Reaction::None)
    );
    assert_eq!(replace("halt"), Mode::Replace(Reaction::Halt));
    assert_eq!(replace("Overlap"), Mode::Replace(Reaction::Overlap));
    for plain in ["REPLAN", "NONE", "x", ""] {
        assert_eq!(replace(plain), Mode::Replace(Reaction::None), "{plain}");
    }
}

/// A document whose BML holds `bml`.
fn with_bml(bml: &str) -> String {
    format!("<fml-apml><bml>{bml}</bml><fml/></fml-apml>")
}

/// The turn manager's nods: signals, where a client's `<head>` does nothing.
#[test]
fn the_heads_of_the_bml_are_signals() {
    let heads = r#"<head id="a" lexeme="NOD" start="0" end="0.3"/>
        <HEAD id="b" lexeme="SHAKE" start="0.3" end="0.7"/>"#;
    let document = parse_with_bml(&with_bml(heads)).unwrap();
    assert!(document.intentions.is_empty());
    let read: Vec<_> = document
        .heads
        .iter()
        .map(|head| {
            assert_eq!(head.modality, Modality::Head);
            assert_eq!(head.expressive.intensity, 1.0);
            (head.id.as_str(), head.lexeme.as_str(), head.start, head.end)
        })
        .collect();
    let nod = ("a", "NOD", Some(0.0), Some(0.3));
    assert_eq!(read, [nod, ("b", "SHAKE", Some(0.3), Some(0.7))]);
    assert_eq!(parse(&with_bml(heads)), Ok(Vec::new()));
}

/// Never ignored in silence.
#[test]
fn what_the_bml_must_not_hold_is_refused() {
    let nod = r#"<head id="a" lexeme="NOD" start="0" end="1"/>"#;
    let speech = r#"<speech id="s1">Hello.</speech>"#;
    let refused = |bml: &str| match parse_with_bml(&with_bml(bml)) {
        Err(FmlError::Unsupported(why)) => why,
        other => panic!("{bml}: {other:?}"),
    };
    for (bml, named) in [
        (r#"<head lexeme="NOD" start="0" end="1"/>"#, "id"),
        (r#"<head id="a" start="0" end="1"/>"#, "lexeme"),
        (r#"<head id="a" lexeme="" start="0" end="1"/>"#, "lexeme"),
        (r#"<head id="a" lexeme="NOD" end="1"/>"#, "start"),
        (r#"<head id="a" lexeme="NOD" start="0"/>"#, "end"),
        (
            r#"<head id="a" lexeme="NOD" start="s1:tm1" end="1"/>"#,
            "start",
        ),
        (
            r#"<head id="a" lexeme="NOD" start="0" end="s1:end+1"/>"#,
            "end",
        ),
        (
            r#"<head id="a" lexeme="NOD" start="0" end="1" amount="1"/>"#,
            "amount",
        ),
        (
            r#"<head id="a" lexeme="NOD" start="0" end="1"><description/></head>"#,
            "description",
        ),
        (r#"<gesture id="g"/>"#, "gesture"),
        (&format!("{nod}{speech}"), "speech"),
        (&format!("{speech}{nod}"), "speech"),
    ] {
        let why = refused(bml);
        assert!(why.contains(named), "{bml}: {why}");
    }
    // As for `parse`.
    let broken = parse_with_bml("<fml-apml>");
    assert!(matches!(broken, Err(FmlError::Xml(_))), "{broken:?}");
    assert_eq!(
        parse_with_bml(&with_bml(speech)).unwrap().intentions,
        parse(&with_bml(speech)).unwrap()
    );
}
