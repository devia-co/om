#!/usr/bin/env python3
"""Turns the output of an end-to-end run into one video and a short report.

Usage: e2e-report.py <input-dir> <output-video.mp4> <output-report.md>

<input-dir> holds what the macOS job exported from the Xcode result bundle:
  manifest.json   which recording belongs to which test (xcresulttool export attachments)
  tests.json      which tests passed or failed (xcresulttool get test-results tests)
  *.mp4           one screen recording per test

The video shows every test in the order it ran, each with a caption saying
which test it is and whether it passed. It is how the owner reviews a change
to the app (ADR 0008), so a run without recordings is an error, not a warning.

Needs ffmpeg with the drawtext filter.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

FONTS = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",  # Ubuntu (CI)
    "/System/Library/Fonts/Helvetica.ttc",  # macOS (local runs)
]
WIDTH = 1280  # pixels; enough to read the app, small enough to load quickly


def humanize(identifier):
    """'OmUITests/testOpensWithAnEmptyTimeline()' -> 'Opens with an empty timeline'."""
    name = identifier.split("/")[-1].removesuffix("()").removeprefix("test")
    words = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", " ", name).split()
    return " ".join(words).capitalize() if words else identifier


def test_results(node, found=None):
    """Walks the tree in tests.json and returns {test identifier: result}."""
    found = {} if found is None else found
    if isinstance(node, dict):
        if node.get("nodeType") == "Test Case" and "nodeIdentifier" in node:
            found[node["nodeIdentifier"]] = node.get("result", "unknown")
        for child in node.get("children", []) + node.get("testNodes", []):
            test_results(child, found)
    return found


def main(input_dir, output_video, output_report):
    results = test_results(json.load(open(os.path.join(input_dir, "tests.json"))))
    manifest = json.load(open(os.path.join(input_dir, "manifest.json")))

    clips = []  # (timestamp, test identifier, file)
    for entry in manifest:
        for attachment in entry.get("attachments", []):
            if attachment["exportedFileName"].endswith(".mp4"):
                clips.append(
                    (
                        attachment.get("timestamp", 0),
                        entry["testIdentifier"],
                        os.path.join(input_dir, attachment["exportedFileName"]),
                    )
                )
    clips.sort()

    recorded = {identifier for _, identifier, _ in clips}
    missing = sorted(set(results) - recorded)

    lines = []
    for identifier, result in results.items():
        mark = "✅" if result == "Passed" else "❌"
        note = "" if identifier in recorded else " (no recording)"
        lines.append(f"- {mark} {humanize(identifier)}{note}")
    passed = sum(1 for result in results.values() if result == "Passed")
    with open(output_report, "w") as report:
        report.write(f"**{passed} of {len(results)} end-to-end tests passed.**\n\n")
        report.write("\n".join(lines) + "\n")

    if not results:
        sys.exit("no end-to-end tests ran")
    if missing:
        sys.exit(f"tests without a screen recording: {missing}")

    font = next((f for f in FONTS if os.path.exists(f)), None)
    if font is None:
        sys.exit("no font found for the captions")

    with tempfile.TemporaryDirectory() as work:
        parts = []
        for index, (_, identifier, source) in enumerate(clips):
            result = results.get(identifier, "unknown")
            caption = os.path.join(work, f"{index}.txt")
            with open(caption, "w") as text:
                text.write(f"{index + 1}/{len(clips)}  {humanize(identifier)}  ({result.lower()})")
            colour = "0x1B5E20" if result == "Passed" else "0xB71C1C"
            part = os.path.join(work, f"{index}.mp4")
            subprocess.run(
                [
                    "ffmpeg", "-v", "error", "-y", "-i", source,
                    "-vf",
                    f"scale={WIDTH}:-2,"
                    f"drawtext=fontfile={font}:textfile={caption}:x=16:y=h-th-16:"
                    f"fontsize=24:fontcolor=white:box=1:boxcolor={colour}@0.9:boxborderw=10,"
                    "fps=30,format=yuv420p",
                    "-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "28", part,
                ],
                check=True,
            )
            parts.append(part)

        playlist = os.path.join(work, "playlist.txt")
        with open(playlist, "w") as listing:
            listing.writelines(f"file '{part}'\n" for part in parts)
        subprocess.run(
            [
                "ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", playlist,
                "-c", "copy", "-movflags", "+faststart", output_video,
            ],
            check=True,
        )


if __name__ == "__main__":
    main(*sys.argv[1:4])
