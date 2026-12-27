use std::{path::Path, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [input, video, report, font] = arguments.as_slice() else {
        eprintln!(
            "usage: om-e2e-report <input-dir> <output-video.mp4> <output-report.md> <font-file>"
        );
        return ExitCode::from(2);
    };
    match om_e2e_report::run(Path::new(input), Path::new(video), Path::new(report), font) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
