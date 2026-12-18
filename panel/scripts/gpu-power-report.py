"""Report battery-side power for the ABBA replay, without assuming a current sign."""
import sys
from pathlib import Path
from statistics import mean


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def load_windows(path):
    runs = []
    start = None
    lines = path.read_text().splitlines()
    require(lines and lines[-1] == "GPU_POWER_OK", "incomplete replay")
    for line in lines:
        fields = line.split()
        if len(fields) < 3 or fields[1] not in ("load_start", "load_end"):
            continue
        t = float(fields[0])
        args = dict(item.split("=", 1) for item in fields[2:])
        if fields[1] == "load_start":
            require(start is None, "overlapping runs")
            start = t, args["backend"]
            continue
        require(start and start[1] == args["backend"], "missing start")
        require(int(args["frames"]) == 800, "frame count changed")
        require(abs(t - start[0] - 40) < 1 and abs(int(args["elapsed_ms"]) - 40000) < 1000,
                "unexpected replay duration")
        runs.append((start[0], t, args))
        start = None
    require(start is None and [r[2]["backend"] for r in runs] == ["cpu", "mali", "mali", "cpu"],
            "expected CPU, Mali, Mali, CPU")
    return runs


def summarize(rows):
    """Integrate consecutive observed samples, excluding unmeasured edges."""
    require(len(rows) >= 10, "too few samples")
    t = [float(r["uptime"]) for r in rows]
    current = [int(r["current_uA"]) / 1000 for r in rows]
    watts = [i * int(r["voltage_uV"]) / 1e9 for i, r in zip(current, rows)]
    dt = [b - a for a, b in zip(t, t[1:])]
    require(min(dt) > 0 and max(dt) < 2.5, "sampling gap")

    def average(values):
        return abs(sum((a + b) * d / 2 for a, b, d in zip(values, values[1:], dt)) / sum(dt))

    return average(current), average(watts)


def report(folder):
    runs = load_windows(folder / "load.log")
    rows = []
    with (folder / "samples").open() as f:
        header = f.readline().split()
        require(header and header[-1] == "health", "missing sample header")
        for line in f:
            fields = line.split(None, len(header) - 1)
            require(len(fields) == len(header), "truncated sample")
            row = dict(zip(header, fields))
            health = row.pop("health")
            row.update(x.split("=", 1) for x in health.split() if "=" in x)
            rows.append(row)
    require(rows and all(r["battery"] == "Discharging" and r["usb"] == r["ac"] == "0"
                         for r in rows), "external power or charging during capture")
    require(all(r["renderer"] == "mali" for r in rows), "live renderer changed")
    for key in ("cycle", "frames"):
        values = [int(r[key]) for r in rows]
        require(values == sorted(values) and values[-1] > values[0],
                f"stalled or restarted panel: {key}")
        print(f"{key}: {values[0]} to {values[-1]}")
    rss = [int(r["rss_pages"]) for r in rows]
    print(f"panel RSS: {min(rss)} to {max(rss)} pages")
    require(len({r["current_uA"] for r in rows}) > 1, "no variation in battery current")
    print("brightness:", sorted({int(r["brightness"]) for r in rows}))
    print("battery %:", rows[0]["capacity"], rows[-1]["capacity"])
    for phase in ("idle1", "idle2"):
        samples = [r for r in rows if r["phase"] == phase]
        amps, watts = summarize(samples)
        print(f"{phase}: {amps:.1f} mA, {watts:.3f} W")
    power = []
    levels = set()
    pages = set()
    for index, (start, end, args) in enumerate(runs, 1):
        name = args["backend"] + str(index)
        # Exclude warmup and allow the battery controller to settle.
        window = [r for r in rows if start + 5 <= float(r["uptime"]) <= end - 1]
        require(len(window) >= 30 and all(r["phase"] == name for r in window),
                f"{name} sampling window incomplete")
        levels.update(r["brightness"] for r in window)
        pages.update((r["page"], r["mode"]) for r in window)
        amps, watts = summarize(window)
        power.append(watts)
        print(f"{name}: {amps:.1f} mA, {watts:.3f} W, {len(window)} samples,"
              f" cpu_ms={args['cpu_ms']} late={args['late']}")
    print("measured windows:", sorted(pages), "brightness", sorted(levels))
    require(len(levels) == 1 and len(pages) == 1, "brightness or screen changed")
    cpu = mean([power[0], power[3]])
    mali = mean(power[1:3])
    print(f"CPU {cpu:.3f} W, Mali {mali:.3f} W, delta {(mali-cpu)*1000:+.1f} mW")
    print(f"Pair deltas: {(power[1]-power[0])*1000:+.1f}, {(power[2]-power[3])*1000:+.1f} mW")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python3 gpu-power-report.py RUN_DIRECTORY")
    try:
        report(Path(sys.argv[1]))
    except (ValueError, OSError, KeyError, TypeError) as e:
        sys.exit(f"Inconclusive: {e}")
