#!/bin/sh
# Look up Wiener Linien stop IDs (RBL numbers) for config.toml [stop].
#
#   scripts/find-stop.sh <part of a stop name>     e.g. scripts/find-stop.sh stephansplatz
#
# Lists every matching stop ID with the lines and directions currently
# served there (from the live monitor API), then a [stop] block per line.
set -eu

[ $# -eq 1 ] || { echo "usage: $0 <part of a stop name>" >&2; exit 2; }
command -v jq >/dev/null || { echo "needs jq" >&2; exit 1; }

STOPS=https://www.wienerlinien.at/ogd_realtime/doku/ogd/wienerlinien-ogd-haltepunkte.csv
MONITOR=https://www.wienerlinien.at/ogd_realtime/monitor

# StopID;DIVA;StopText;Municipality;...  (StopID is the RBL number)
ids=$(curl -fsS "$STOPS" |
  awk -F';' -v q="$1" 'NR > 1 && index(tolower($3), tolower(q)) { print $1 }' |
  head -n 40)
[ -n "$ids" ] || { echo "no stop name contains '$1'" >&2; exit 1; }

query=$(printf '%s\n' "$ids" | sed 's/^/stopId=/' | paste -sd'&' -)
lines=$(curl -fsS "$MONITOR?$query" | jq -c '
  [ .data.monitors[]
    | .locationStop.properties as $s
    | .lines[]
    | { rbl: $s.attributes.rbl, stop: $s.title, line: .name, towards: .towards } ]
  | unique')

printf '%s' "$lines" | jq -r '
  if length == 0 then "no departures listed right now (try again in daytime)"
    else
      (["RBL", "STOP", "LINE", "TOWARDS"], (.[] | [.rbl, .stop, .line, .towards]))
        as $row | $row | @tsv
    end' | column -t -s "$(printf '\t')"

echo
echo "# config.toml, one candidate per line and stop:"
printf '%s' "$lines" | jq -r '
  map(del(.towards)) | unique | group_by([.line, .stop])[]
  | "[stop]\ntitle  = \"\(.[0].line) \(.[0].stop)\"\nline   = \"\(.[0].line)\"\nstopId = [\(map(.rbl | tostring) | join(", "))]\n"'
