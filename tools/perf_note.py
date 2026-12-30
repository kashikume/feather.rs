"""Writes a performance note for demo 26 (the city benchmark) measured on Windows.

    python tools/perf_note.py --commit <commit> --reports <file.json>... [--baseline <note.md>]
                              [--title <what changed>]
                              [--before-commit <commit> --before-reports <file.json>...]

The reports are the runs' `bench/<unix time>_<level>.json` (one per load level). The note goes
to `doc/perf/<date>_<hhmm>_<short commit>.md` (the time it is written, so that several a day
sort by time), the reports, unchanged, to the folder of the same name (`windows/`). It gives
the commit, the toolchain, this computer's hardware (read with PowerShell), the settings the
reports say, the results by level and by camera, and with `--baseline` (an earlier note) how
each level's frame rate changed against it. With `--before-commit` and `--before-reports`
(instead of `--baseline`) the comparison is with an earlier build measured in the same session,
whose reports are kept too (`windows-before/`). See doc/perf/ and the README's *The city
benchmark*.
"""

import argparse
import datetime
import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PERF = ROOT / "doc" / "perf"
LEVELS = ["light", "medium", "heavy", "extreme"]


def run(*args: str) -> str:
    return subprocess.run(args, capture_output=True, text=True, encoding="utf-8", check=True, cwd=ROOT).stdout.strip()


def powershell(command: str) -> str:
    return run("powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding = [Text.Encoding]::UTF8; " + command)


def hardware() -> list[tuple[str, str]]:
    system = powershell("$c = Get-CimInstance Win32_ComputerSystem; \"$($c.Manufacturer)|$($c.Model)|$($c.TotalPhysicalMemory)\"").split("|")
    cpu = powershell("$p = Get-CimInstance Win32_Processor; \"$($p.Name)|$($p.NumberOfCores)|$($p.MaxClockSpeed)\"").split("|")
    gpu = powershell("$g = Get-CimInstance Win32_VideoController | Select-Object -First 1; \"$($g.Name)|$($g.DriverVersion)|$($g.DriverDate.ToString('yyyy-MM-dd'))|$($g.CurrentHorizontalResolution)|$($g.CurrentVerticalResolution)|$($g.CurrentRefreshRate)\"").split("|")
    os = powershell("$o = Get-CimInstance Win32_OperatingSystem; \"$($o.Caption)|$($o.Version)\"").split("|")
    power = powershell("$b = Get-CimInstance Win32_Battery; if ($b) { \"$($b.BatteryStatus)|$($b.EstimatedChargeRemaining)\" } else { 'none|' }").split("|")
    # powercfg writes UTF-8 into a pipe, or else the console's code page.
    raw = subprocess.run(["powercfg", "/getactivescheme"], capture_output=True, check=True).stdout
    try:
        scheme = raw.decode("utf-8").strip()
    except UnicodeDecodeError:
        scheme = raw.decode("oem").strip()
    scheme = scheme[scheme.find("(") + 1:scheme.rfind(")")] if "(" in scheme else scheme
    plugged = "on the charger" if power[0] == "2" else "on battery" if power[0] == "1" else f"battery status {power[0]}"
    memory = int(system[2])
    return [
        ("Computer", f"{system[0]} {system[1]}, {round(memory / 2**30)} GB RAM ({memory:,} bytes)"),
        ("CPU", f"{cpu[0]}, {cpu[1]} cores, {int(cpu[2]) / 1000:.1f} GHz"),
        ("GPU", f"{gpu[0]}, driver {gpu[1]} ({gpu[2]})"),
        ("OS", f"{os[0]} {os[1]}"),
        ("Display", f"{gpu[3]}×{gpu[4]}, {gpu[5]} Hz"),
        ("Power", f"{plugged} (battery {power[1]} %), power plan *{scheme}*"),
    ]


def load(paths: list[Path]) -> dict[str, dict]:
    reports = {}
    for path in paths:
        report = json.loads(path.read_text(encoding="utf-8"))
        reports[report["level"]] = report | {"_path": path}
    return dict(sorted(reports.items(), key=lambda kv: LEVELS.index(kv[0])))


def baseline_reports(note: Path) -> dict[str, dict]:
    folder = note.with_suffix("") / "windows"
    return load(sorted(folder.glob("*.json")))


def fmt(x: float, digits: int = 1) -> str:
    return f"{x:,.{digits}f}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--reports", required=True, nargs="+", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--title", default="")
    parser.add_argument("--before-commit")
    parser.add_argument("--before-reports", nargs="+", type=Path)
    args = parser.parse_args()
    if bool(args.before_commit) != bool(args.before_reports):
        parser.error("--before-commit and --before-reports go together")
    if args.before_commit and args.baseline:
        parser.error("give --baseline or --before-commit, not both")

    full = run("git", "rev-parse", args.commit)
    short = full[:7]
    when, subject = run("git", "show", "-s", "--format=%ci%x00%s", full).split("\0")
    subject = subject.split(". ")[0].split(" (")[0] if len(subject) > 120 else subject
    now = datetime.datetime.now()
    name = f"{now:%Y-%m-%d_%H%M}_{short}"
    reports = load(args.reports)
    first = next(iter(reports.values()))
    base = baseline_reports(args.baseline) if args.baseline else load(args.before_reports or [])

    folder = PERF / name / "windows"
    folder.mkdir(parents=True, exist_ok=True)
    for report in reports.values():
        shutil.copy2(report["_path"], folder / report["_path"].name)

    if args.before_reports:
        before = PERF / name / "windows-before"
        before.mkdir(parents=True, exist_ok=True)
        for report in base.values():
            shutil.copy2(report["_path"], before / report["_path"].name)

    rustc = run("rustc", "--version")
    out = []
    w = out.append
    w(f"# Performance: demo 26 (city benchmark) on Windows, {now:%Y-%m-%d %H:%M}")
    w("")
    if args.title:
        w(args.title)
        w("")
    w(f"The reports the runs wrote are next to this note, unchanged: [windows/]({name}/windows) "
      "(`<unix time>_<level>.json`; see the README's *The city benchmark*). Written by "
      "`tools/perf_note.py`.")
    w("")
    w("## What was measured")
    w("")
    w(f"- **Commit**: `{full}` (`{short}`, *{subject}*, {when}).")
    w(f"- **Toolchain**: {rustc}.")
    w(f"- **Build**: `cargo build --release -p testapp` ({first['os']}, {first['arch']}, "
      f"{first['profile']}), drawing area {first['window'][0]}×{first['window'][1]}.")
    w(f"- **Settings**: shadows {first['shadow_map'] or 'off'}, culling {'on' if first['culling'] else 'off'}, "
      f"extras {'on' if first['extras'] else 'off'}, interiors {'on' if first['interiors'] else 'off'}, "
      f"rooms {'on' if first['rooms'] else 'off'}, levels of detail {'on' if first.get('lods') else 'off'}, MSAA {first['msaa']}; each run started with "
      "`start_run` in `state.json`, on a newly created demo.")
    w("- **A run**: 2 s of warm-up, then 10 s on each camera, the demo's clock 1/60 s a frame, so "
      "every run draws the same 2,400 measured frames.")
    if args.baseline:
        w(f"- **Compared with**: [{args.baseline.stem}]({args.baseline.name}) (the same computer and settings).")
    if args.before_commit:
        w(f"- **Compared with**: `{run('git', 'rev-parse', '--short=7', args.before_commit)}`, built and run in the "
          f"same session, the two builds in turn at each level (reports: [windows-before/]({name}/windows-before)).")
    w("")
    w("| | |")
    w("| --- | --- |")
    for key, value in hardware():
        w(f"| {key} | {value} |")
    w("")
    w("## Results")
    w("")
    w("All cameras together (2,400 frames); *collect* is the engine's collect time, *update* the "
      "demo's own (ms, means).")
    w("")
    if base:
        w("| Level | Nodes | fps | before | change | mean / p95 ms | before | collect | before | update |")
        w("| ----- | ----- | --- | ------ | ------ | ------------- | ------ | ------- | ------ | ------ |")
    else:
        w("| Level | Nodes | fps | mean / p95 ms | collect | update |")
        w("| ----- | ----- | --- | ------------- | ------- | ------ |")
    for level, r in reports.items():
        t = r["total"]
        fm = t["frame_ms"]
        if base and level in base:
            b = base[level]["total"]
            change = (t["fps"] / b["fps"] - 1) * 100
            w(f"| {level.capitalize()} | {r['nodes']:,} | {fmt(t['fps'])} | {fmt(b['fps'])} | {change:+.1f} % | "
              f"{fmt(fm['mean'])} / {fmt(fm['p95'])} | {fmt(b['frame_ms']['mean'])} / {fmt(b['frame_ms']['p95'])} | "
              f"{fmt(t['collect_ms'], 2)} | {fmt(b['collect_ms'], 2)} | {fmt(t['update_ms'], 2)} |")
        else:
            w(f"| {level.capitalize()} | {r['nodes']:,} | {fmt(t['fps'])} | {fmt(fm['mean'])} / {fmt(fm['p95'])} | "
              f"{fmt(t['collect_ms'], 2)} | {fmt(t['update_ms'], 2)} |")
    w("")
    # Reports from demo 26 after the frame timing split (FrameStats::timings) have it.
    parts = ["update", "prepare", "sync", "wait", "draw_items", "sort", "pack", "upload", "record", "present"]
    if all("cpu_ms" in r["total"] for r in reports.values()):
        w("### Where the frame's time goes")
        w("")
        w("The engine's split of each frame (`FrameTimings`), ms per frame, all cameras: the app's update, "
          "preparing the scenes (animations, node transforms and uniforms), syncing the GPU state, waiting "
          "for the GPU or the display, then collecting the draws (walking the nodes, sorting, packing), "
          "uploading the uniforms, recording, and presenting.")
        w("")
        w("| Level | " + " | ".join(p.replace("_", " ") for p in parts) + " | sum | frame |")
        w("|" + " --- |" * (len(parts) + 3))
        for level, r in reports.items():
            c = r["total"]["cpu_ms"]
            w(f"| {level.capitalize()} | " + " | ".join(fmt(c[p], 2) for p in parts)
              + f" | {fmt(sum(c[p] for p in parts), 2)} | {fmt(r['total']['frame_ms']['mean'], 2)} |")
        w("")
    # Reports from demo 26 after the GPU timing plan (FrameStats::gpu) have it, where the GPU can.
    if all(r["total"].get("gpu_ms") for r in reports.values()):
        gpu_parts = ["total", "shadows", "textures", "main"]
        compared = [level for level in reports if level in base and base[level]["total"].get("gpu_ms")]
        w("### The GPU's time")
        w("")
        w("`GpuTimings`, ms per frame, means. *total* is what the GPU took; the parts split it by when each "
          "was finished, which isn't always what each costs (a GPU may work on the main pass during the "
          "shadow passes). *cpu work*: the CPU's split above without *sync*, *wait* and *present*, where "
          "it may wait for the GPU or the display.")
        w("")
        head = ("| Level | Camera | " + " | ".join(gpu_parts) + " |"
                + (" total before |" if compared else "") + " cpu work | frame |")
        w(head)
        w("|" + " --- |" * (head.count("|") - 1))
        waits = ("sync", "wait", "present")
        for level, r in reports.items():
            rows = [("*all*", r["total"], base[level]["total"] if level in compared else None)]
            rows += [(v["view"], v, base[level]["views"][k] if level in compared else None)
                     for k, v in enumerate(r["views"])]
            for name_, v, b in rows:
                g = v.get("gpu_ms")
                if not g:
                    continue
                before = ""
                if compared:
                    b_gpu = b.get("gpu_ms") if b else None
                    before = f" {fmt(b_gpu['total'], 2)} |" if b_gpu else " |"
                work = sum(ms for part, ms in v["cpu_ms"].items() if part not in waits)
                w(f"| {level.capitalize()} | {name_} | " + " | ".join(fmt(g[p], 2) for p in gpu_parts)
                  + f" |{before} {fmt(work, 2)} | {fmt(v['frame_ms']['mean'], 2)} |")
        w("")
    w("### Per camera")
    w("")
    w("Draws, culled nodes and shadow draws are means per frame; times in ms." + (" *fps before*: the baseline's." if base else ""))
    w("")
    head = "| Level | Camera | fps |" + (" fps before |" if base else "") + " mean | p95 | p99 | worst | draws | culled | shadow | collect | update |"
    w(head)
    w("|" + " --- |" * (head.count("|") - 1))
    for level, r in reports.items():
        for k, v in enumerate(r["views"]):
            fm = v["frame_ms"]
            before = f" {fmt(base[level]['views'][k]['fps'])} |" if base and level in base else (" |" if base else "")
            w(f"| {level.capitalize()} | {v['view']} | {fmt(v['fps'])} |{before} {fmt(fm['mean'])} | {fmt(fm['p95'])} | "
              f"{fmt(fm['p99'])} | {fmt(fm['worst'])} | {v['draws']:,.0f} | {v['culled']:,.0f} | {v['shadow_draws']:,.0f} | "
              f"{fmt(v['collect_ms'], 2)} | {fmt(v['update_ms'], 2)} |")
    w("")
    # Reports from demo 26 after 2026-12-30 count the triangles.
    if all("triangles" in v for r in reports.values() for v in r["views"]):
        w("### Triangles per camera")
        w("")
        w("Millions per frame, means, of every node drawn: the main pass's and the shadow map's.")
        w("")
        w("| Level | Camera | main | shadows |")
        w("| --- | --- | --- | --- |")
        for level, r in reports.items():
            for v in r["views"]:
                w(f"| {level.capitalize()} | {v['view']} | {fmt(v['triangles'] / 1e6, 2)} | "
                  f"{fmt(v['shadow_triangles'] / 1e6, 2)} |")
        w("")
    # Reports from demo 26 after engine improvement 6 also count what the frames bound.
    if all("set_binds" in v for r in reports.values() for v in r["views"]):
        w("### Binds per camera")
        w("")
        w("What each frame's command buffer bound, all scenes, means per frame: pipelines, draws with other "
          "descriptor sets than the draw before (another material's textures), and mesh buffers (vertex and index).")
        w("")
        calls = all("set_calls" in v for r in reports.values() for v in r["views"])
        draw_calls = all("draw_calls" in v for r in reports.values() for v in r["views"])
        shadow_calls = all("shadow_draw_calls" in v for r in reports.values() for v in r["views"])
        w("| Level | Camera | city draws |" + (" draw calls |" if draw_calls else "")
          + (" shadow casters | shadow calls |" if shadow_calls else "")
          + " pipelines | descriptor sets |" + (" set binds issued |" if calls else "") + " mesh buffers |")
        w("| --- | --- | --- |" + (" --- |" if draw_calls else "") + (" --- | --- |" if shadow_calls else "")
          + " --- | --- |" + (" --- |" if calls else "") + " --- |")
        for level, r in reports.items():
            for v in r["views"]:
                w(f"| {level.capitalize()} | {v['view']} | {v['draws']:,.0f} |"
                  + (f" {v['draw_calls']:,.0f} |" if draw_calls else "")
                  + (f" {v['shadow_draws']:,.0f} | {v['shadow_draw_calls']:,.0f} |" if shadow_calls else "")
                  + f" {fmt(v['pipeline_binds'])} | "
                  f"{v['set_binds']:,.0f} |" + (f" {v['set_calls']:,.0f} |" if calls else "")
                  + f" {v['buffer_binds']:,.0f} |")
        w("")
    note = PERF / f"{name}.md"
    note.write_text("\n".join(out), encoding="utf-8", newline="\n")
    print(note)


if __name__ == "__main__":
    main()
