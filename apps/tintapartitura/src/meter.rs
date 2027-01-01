//! Changing the meter of a score that has music: what the window, the command line and the
//! MCP server all ask the same way, so that they get the same answer.

use craft_notation::{InnerMeters, Leftover, MeterChange, MeterMode, MeterPlan};

use crate::{Document, Error};

/// What a change of meter is asked with. Measures count from 1, and `to` is included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MeterArgs {
    /// `signature` (only the sign), `rebar` (count the music into new measures) or `scale`
    /// (longer or shorter notes, then counted again). There is no default.
    pub mode: Option<String>,
    pub beats: Option<u8>,
    pub beat_type: Option<u8>,
    /// `2/1`, `2`, `1/2`, `1/4` or `4`; for `scale`.
    pub ratio: Option<String>,
    pub from: Option<usize>,
    pub to: Option<usize>,
    /// `ask` (the default), `single` or `until-next`: what to do with signs of meter inside.
    pub inner: Option<String>,
    /// `block` (the default), `pad` or `short`: music left after the last whole measure.
    pub remainder: Option<String>,
    /// Tempo marks follow the new lengths; on unless said `false`.
    pub keep_tempo: Option<bool>,
    /// For `signature`: go on although some measures do not fill the new meter.
    pub confirm: Option<bool>,
    /// Only say what would happen (the command line; the MCP server has its own flag).
    pub dry_run: Option<bool>,
}

fn yes(value: &str) -> Option<bool> {
    match value {
        "yes" | "true" | "on" => Some(true),
        "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

impl MeterArgs {
    /// `mode=scale,meter=3/4,ratio=2/1,range=1-47,inner=single,remainder=pad,tempo=no,confirm=yes`
    pub fn parse(text: &str) -> Result<MeterArgs, String> {
        let mut args = MeterArgs::default();
        for pair in text.split(',').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').ok_or_else(|| format!("`{pair}` is not key=value"))?;
            let bad = || format!("`{key}` cannot be `{value}`");
            match key {
                "mode" => args.mode = Some(value.to_owned()),
                "meter" => {
                    let (beats, unit) = value.split_once('/').ok_or_else(bad)?;
                    args.beats = Some(beats.parse().map_err(|_| bad())?);
                    args.beat_type = Some(unit.parse().map_err(|_| bad())?);
                }
                "ratio" => args.ratio = Some(value.to_owned()),
                "range" => {
                    let (from, to) = value.split_once('-').ok_or_else(bad)?;
                    args.from = Some(from.parse().map_err(|_| bad())?);
                    args.to = (!to.is_empty()).then(|| to.parse().map_err(|_| bad())).transpose()?;
                }
                "inner" => args.inner = Some(value.to_owned()),
                "remainder" => args.remainder = Some(value.to_owned()),
                "tempo" => args.keep_tempo = Some(matches!(value, "keep" | "follow") || yes(value).ok_or_else(bad)?),
                "dry-run" => args.dry_run = Some(yes(value).ok_or_else(bad)?),
                "confirm" => args.confirm = Some(yes(value).ok_or_else(bad)?),
                _ => return Err(format!("unknown key `{key}`")),
            }
        }
        Ok(args)
    }

    /// The change asked for, or what is wrong with the ask.
    pub fn build(&self) -> Result<MeterChange, String> {
        let mode = match self.mode.as_deref() {
            Some("signature" | "signature-only") => MeterMode::SignatureOnly,
            Some("rebar" | "regroup") => MeterMode::Regroup,
            Some("scale") => MeterMode::Scale,
            Some(other) => return Err(format!("`mode` is signature, rebar or scale, not `{other}`")),
            None => return Err("`mode` is signature, rebar or scale".into()),
        };
        let beats = self.beats.ok_or("`beats` is 1 to 32")?;
        let beat_type = self.beat_type.ok_or("`beatType` is 1, 2, 4, 8, 16 or 32")?;
        let ratio = match (mode, self.ratio.as_deref()) {
            (MeterMode::Scale, Some(text)) => {
                let (times, per) = text.split_once('/').unwrap_or((text, "1"));
                (
                    times.trim().parse().map_err(|_| "`ratio` is 2/1, 4/1, 1/2 or 1/4")?,
                    per.trim().parse().map_err(|_| "`ratio` is 2/1, 4/1, 1/2 or 1/4")?,
                )
            }
            (MeterMode::Scale, None) => return Err("`ratio` is 2/1, 4/1, 1/2 or 1/4".into()),
            _ => (1, 1),
        };
        let measure = |n: Option<usize>, name: &str| {
            n.map(|n| n.checked_sub(1).ok_or_else(|| format!("`{name}` counts from 1")))
                .transpose()
        };
        let inner = match self.inner.as_deref() {
            None | Some("ask") => InnerMeters::Ask,
            Some("single") => InnerMeters::Single,
            Some("until-next") => InnerMeters::UntilNext,
            Some(other) => return Err(format!("`inner` is ask, single or until-next, not `{other}`")),
        };
        let leftover = match self.remainder.as_deref() {
            None | Some("block") => Leftover::Block,
            Some("pad") => Leftover::Pad,
            Some("short") => Leftover::Short,
            Some(other) => return Err(format!("`remainder` is block, pad or short, not `{other}`")),
        };
        Ok(MeterChange {
            mode,
            beats,
            beat_type,
            from: measure(self.from, "from")?.unwrap_or(0),
            to: measure(self.to, "to")?,
            inner,
            allow_mismatch: self.confirm.unwrap_or(false),
            leftover,
            ratio,
            preserve_tempo: self.keep_tempo.unwrap_or(true),
        })
    }
}

/// The plan in a line or two, for the command line.
pub fn describe_plan(plan: &MeterPlan) -> String {
    if plan.unchanged {
        return "no change".into();
    }
    let mut out = format!("measures {} -> {}", plan.measures_before, plan.measures_after);
    for (on, what) in [
        (plan.short_last, "the last measure is left short"),
        (plan.padded, "rests fill the last measure"),
        (plan.restored, "the old meter comes back after the passage"),
    ] {
        if on {
            out.push_str("; ");
            out.push_str(what);
        }
    }
    if plan.mismatched > 0 {
        out.push_str(&format!("; {} measures do not fill the meter", plan.mismatched));
    }
    if plan.removed_signs > 0 {
        out.push_str(&format!("; {} signs of meter inside are removed", plan.removed_signs));
    }
    if plan.tempo_marks > 0 {
        out.push_str(&format!("; {} tempo marks follow", plan.tempo_marks));
    }
    out
}

impl Document {
    /// What [`Document::change_meter`] would do; the score is not touched.
    pub fn preview_meter_change(&self, change: &MeterChange) -> Result<MeterPlan, Error> {
        Ok(self.editor.preview_meter_change(change)?)
    }

    /// Changes the meter of a passage in every instrument, as one step to take back.
    pub fn change_meter(&mut self, change: &MeterChange) -> Result<MeterPlan, Error> {
        let plan = self.editor.change_meter(change)?;
        if !plan.unchanged {
            self.laid_out_again()?;
        }
        Ok(plan)
    }
}
