//! How a request joins those that still play (`Mode.java`).

/// The `composition` of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// It starts now, over the others.
    #[default]
    Blend,
    /// It starts when the last of the others ends.
    Append,
    /// It starts now, and the others stop.
    Replace(Reaction),
}

/// What the arms do when a `replace` interrupts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    /// They go over to the new request in 10 frames.
    None,
    /// They hold their pose, let it sink, hold it again, then go over to the new request.
    Halt,
    /// They raise their pose, hold it, then go over to the new request.
    Overlap,
}

impl Mode {
    /// The attributes `composition`, by its exact name, and `reaction_type`, case ignored
    /// (`CompositionType.interpret`, `ReactionType.interpret`). Anything else is `blend`, and no reaction; so is
    /// `REPLAN`, a plain `replace` in Java too (`BodyAnimationBapBlender.java:180-196`).
    pub fn read(composition: Option<&str>, reaction: Option<&str>) -> Mode {
        match composition {
            Some("append") => Mode::Append,
            Some("replace") => Mode::Replace(match reaction.map(str::to_uppercase).as_deref() {
                Some("HALT") => Reaction::Halt,
                Some("OVERLAP") => Reaction::Overlap,
                _ => Reaction::None,
            }),
            _ => Mode::Blend,
        }
    }
}
