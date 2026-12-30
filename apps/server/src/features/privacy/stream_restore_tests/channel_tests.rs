use super::*;

// ---- channels ----------------------------------------------------------------------------

#[test]
fn two_channels_interleaved() {
    let map = test_map();
    // OpenAI: content and reasoning of one choice, and a second choice.
    // Claude: three blocks. Responses: text, reasoning, and a tool of three output items.
    let plan: [(Kind, u64, &str, &str); 3] = [
        (Kind::Text, 0, "a <RTX_EM", "AIL_1> b"),
        (Kind::Reasoning, 0, "c <RTX_CARD_1", "_4321> d"),
        (Kind::Tool, 1, "{\"k\":\"<RTX_SECR", "ET_1>\"}"),
    ];
    for format in FORMATS {
        let groups: Vec<u64> = match format {
            // OpenAI keeps text and reasoning in the same choice.
            FormatLabel::OpenAi => vec![0, 0, 1],
            _ => vec![0, 1, 2],
        };
        let mut frames = Vec::new();
        for (i, (kind, _, first, _)) in plan.iter().enumerate() {
            frames.push(delta(format, *kind, groups[i], first));
        }
        for (i, (kind, _, _, second)) in plan.iter().enumerate() {
            frames.push(delta(format, *kind, groups[i], second));
        }
        frames.push(stream_end(format));
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames);
        let channels = channels_of(format, &out);
        same(channels.len(), 3, "three channels");
        for (i, (kind, _, first, second)) in plan.iter().enumerate() {
            let lane = lane_of(format, *kind);
            let got = channels.get(&ChannelKey {
                group: groups[i],
                lane,
            });
            let want = expected(&map, *kind, &format!("{first}{second}"));
            assert!(got == Some(&want), "{format:?} channel {i}");
        }
        same(restorer.stats(), stats_of(3, 0, 0), "stats");
    }
}

#[test]
fn end_of_one_group_does_not_flush_another_group() {
    for format in [
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
        FormatLabel::OpenAi,
    ] {
        let mut restorer = restorer(format);
        let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "x <RTX_EM"));
        out.extend(restorer.on_frame(delta(format, Kind::Text, 1, "y <RTX_CA")));
        // Group 0 ends: its tail goes out, the tail of group 1 stays held.
        out.extend(restorer.on_frame(group_end(format, 0)));
        let channels = channels_of(format, &out);
        let first = ChannelKey {
            group: 0,
            lane: Lane::Text(0),
        };
        let second = ChannelKey {
            group: 1,
            lane: Lane::Text(0),
        };
        assert!(
            channels.get(&first).map(String::as_str) == Some("x <RTX_EM"),
            "group 0 flushed"
        );
        assert!(
            channels.get(&second).map(String::as_str) == Some("y "),
            "group 1 still held"
        );
        let tail = restorer.finish();
        same(
            only_channel(format, &tail),
            "<RTX_CA".into(),
            "group 1 released by finish",
        );
    }
}

#[test]
fn channel_can_start_again_after_its_end() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "one <RTX_EMAIL"),
                group_end(format, 0),
                delta(format, Kind::Text, 0, "_1> two"),
            ],
        );
        // The first tail was released at the end, so the placeholder was cut: no restore.
        same(
            only_channel(format, &out),
            "one <RTX_EMAIL_1> two".into(),
            "text kept as is",
        );
        same(restorer.stats().restored, 0, "nothing restored");
    }
}
