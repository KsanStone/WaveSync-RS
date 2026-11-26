use anyhow::{Context, Result, ensure};
use profiling::puffin::{Reader, ScopeCollection, Stream};
use std::io::{self, BufWriter, Write};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let seconds: u64 = std::env::args().nth(1).map_or(Ok(10), |arg| arg.parse())?;
    ensure!(
        (1..=300).contains(&seconds),
        "capture duration must be 1–300 seconds"
    );
    let client = puffin_http::Client::new("127.0.0.1:8585".into());
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(
        output,
        "frame\tthread\tthread_start_ns\tdepth\tscope\tstart_ns\tduration_ns"
    )?;
    let mut last = None;
    while Instant::now() < deadline {
        let (scopes, frames) = {
            let view = client.frame_view();
            let frames: Vec<_> = view
                .recent_frames()
                .filter(|frame| last.is_none_or(|last| frame.frame_index() > last))
                .cloned()
                .collect();
            (view.scope_collection().clone(), frames)
        };
        for frame in frames {
            let frame = frame.unpacked().context("unpack Puffin frame")?;
            for (thread, stream) in &frame.thread_streams {
                write_scopes(
                    &mut output,
                    &scopes,
                    &stream.stream,
                    Reader::from_start(&stream.stream),
                    frame.frame_index(),
                    &thread.name,
                    thread.start_time_ns,
                    0,
                    u64::MAX,
                )?;
            }
            last = Some(frame.frame_index());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    output.flush()?;
    ensure!(
        last.is_some(),
        "No frames received. Start WaveSync with cpu-profiling and enable Capture CPU profile in Settings."
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_scopes(
    output: &mut impl Write,
    scopes: &ScopeCollection,
    stream: &Stream,
    reader: Reader<'_>,
    frame: u64,
    thread: &str,
    thread_start_ns: Option<i64>,
    depth: usize,
    end: u64,
) -> Result<()> {
    for scope in reader {
        let scope = scope.map_err(|error| anyhow::anyhow!("read scope: {error:?}"))?;
        if scope.child_begin_position >= end {
            break;
        }
        let name = scopes
            .fetch_by_id(&scope.id)
            .map_or("<unknown>", |scope| scope.name().as_ref());
        writeln!(
            output,
            "{frame}\t{}\t{}\t{depth}\t{}\t{}\t{}",
            thread.replace(['\t', '\n', '\r'], " "),
            thread_start_ns.map_or_else(String::new, |start| start.to_string()),
            name.replace(['\t', '\n', '\r'], " "),
            scope.record.start_ns,
            scope.record.duration_ns,
        )?;
        if scope.child_begin_position < scope.child_end_position {
            write_scopes(
                output,
                scopes,
                stream,
                Reader::with_offset(stream, scope.child_begin_position)
                    .map_err(|error| anyhow::anyhow!("read child scope: {error:?}"))?,
                frame,
                thread,
                thread_start_ns,
                depth + 1,
                scope.child_end_position,
            )?;
        }
        if scope.next_sibling_position >= end {
            break;
        }
    }
    Ok(())
}
