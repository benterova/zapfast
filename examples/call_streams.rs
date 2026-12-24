//! Opens a call's microphone and speaker as a call does and plays a tone through them, without a
//! call, an account or a network. For testing how the sound system treats the two together.
//!
//! ```sh
//! cargo run --release --example call_streams -- [seconds] [jitter in ms] [packets.json]
//! ```
//!
//! Never run it on a machine whose sound someone hears: it plays a 440 Hz tone on the default
//! output and records the default microphone, whose samples are counted and thrown away.
//!
//! The tone arrives as the engine sends the peer's voice: a 20 ms slice every 20 ms, each held up
//! by a different part of the jitter. With a file of captured MLow packets, a JSON list of hex
//! strings such as whatsapp-rust's `inbound_capture_frames.json`, their decoded voice plays over
//! and over instead of the tone.

use std::time::{Duration, Instant};

use zapfast::call_audio::{AudioInput, AudioOutput, FarEnd, RATE};

/// The voice in a file of captured MLow packets, as the engine hands it to the speaker.
fn voice(path: &str) -> Vec<i16> {
    let packets: Vec<String> =
        serde_json::from_slice(&std::fs::read(path).expect("the packets can be read"))
            .expect("a list of hex strings");
    let mut decoder = whatsapp_rust::wacore::voip::mlow::MlowDecoder::new();
    let started = Instant::now();
    let voice: Vec<i16> = packets
        .iter()
        .flat_map(|packet| {
            let bytes: Vec<u8> = (0..packet.len() / 2)
                .map(|at| u8::from_str_radix(&packet[2 * at..2 * at + 2], 16).expect("hex"))
                .collect();
            decoder.decode(&bytes)
        })
        .map(|sample| (sample * 32767.0) as i16)
        .collect();
    let loudest = voice.iter().map(|sample| sample.unsigned_abs()).max();
    println!(
        "{} packets decoded to {} ms in {} ms, loudest sample {}",
        packets.len(),
        voice.len() * 1000 / RATE as usize,
        started.elapsed().as_millis(),
        loudest.unwrap_or(0),
    );
    voice
}

const SLICE: usize = RATE as usize / 50;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    env_logger::init();
    let mut numbers = std::env::args().skip(1).filter_map(|arg| arg.parse().ok());
    let seconds: u64 = numbers.next().unwrap_or(10);
    let jitter: u64 = numbers.next().unwrap_or(0);

    let captured = std::env::args().nth(3).map(|path| voice(&path));
    if seconds == 0 {
        return;
    }

    let far_end = FarEnd::new();
    let (output, speaker) = AudioOutput::spawn(None, &far_end);
    let (input, microphone) = AudioInput::spawn(None, &far_end);
    let heard = tokio::spawn(async move {
        let mut samples = 0;
        while let Ok(frame) = microphone.recv().await {
            samples += frame.len();
        }
        samples
    });

    let started = Instant::now();
    let mut dropped = 0;
    for slice in 0..seconds * 50 {
        let late = if jitter == 0 {
            0
        } else {
            slice * 7919 % jitter
        };
        let due = started + Duration::from_millis(slice * 20 + late);
        tokio::time::sleep_until(due.into()).await;
        let from = slice as usize * SLICE;
        let tone = (from..from + SLICE)
            .map(|at| {
                if let Some(voice) = &captured {
                    return voice[at % voice.len()];
                }
                let turns = at as f64 * 440.0 / f64::from(RATE);
                ((turns * std::f64::consts::TAU).sin() * 8_000.0) as i16
            })
            .collect();
        dropped += usize::from(speaker.try_send(tone).is_err());
    }
    println!(
        "speaker opens {} stalls {} restarts {}, slices dropped {dropped}",
        output.opens.load(std::sync::atomic::Ordering::Relaxed),
        output.stalls.load(std::sync::atomic::Ordering::Relaxed),
        output.restarts.load(std::sync::atomic::Ordering::Relaxed),
    );
    drop(input);
    drop(output);
    if let Ok(Ok(samples)) = tokio::time::timeout(Duration::from_secs(2), heard).await {
        println!("microphone: {} ms", samples * 1000 / RATE as usize);
    }
}
