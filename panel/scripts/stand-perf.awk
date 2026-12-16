# Reference p50/p95 in microseconds on the CGS1, panel/docs/COMPARE.md.
BEGIN {
    reference["Menu down=true"] = "9360 9770"
    reference["Menu down=false"] = "8650 9740"
    reference["Location(List) down=true"] = "8870 13600"
    reference["Location(List) down=false"] = "8220 9560"
    reference["saver=1 minute"] = "8160 8820"
    reference["saver=1 midnight"] = "10520 11770"
    reference["saver=2 minute"] = "8350 9020"
    reference["saver=2 midnight"] = "10580 11870"
}
function abs(x) { return x < 0 ? -x : x }
{
    name = $1 " " $2
    if (!(name in reference) || seen[name]++ ||
        $4 !~ /^p50=[0-9]+$/ || $5 !~ /^p95=[0-9]+$/) {
        print "Unexpected benchmark row: " $0 > "/dev/stderr"
        bad = 1
        exit 1
    }
    split(reference[name], target, " ")
    median = 100 * (substr($4, 5) / target[1] - 1)
    tail = 100 * (substr($5, 5) / target[2] - 1)
    sum50 += abs(median)
    sum95 += abs(tail)
    if (verbose) printf "%s  vs CGS1: p50=%+.1f%% p95=%+.1f%%\n", $0, median, tail
}
END {
    if (bad || NR != 8) exit 1
    # Mean absolute percentage errors. Both percentiles count equally.
    error = (sum50 + sum95) / 16
    printf "CPUS=%s  mean error=%.2f%%  p50 error=%.2f%%  p95 error=%.2f%%\n", cpus, error, sum50 / 8, sum95 / 8
    if (scores != "") print error, cpus >> scores
}
