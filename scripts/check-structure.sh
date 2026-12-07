#!/usr/bin/env bash
# Source guardrails. Thresholds: VNOX_MAX_FILE_LINES=300,
# VNOX_MAX_FILES_PER_DIR=4. VNOX_STRUCTURE_MODE=error (default) or warn.
# Optional first argument selects a fixture/source root; otherwise use this repo.
# Requires Bash 4+, find, sort, awk and Perl (multiline source checks).
set -euo pipefail

MAX="${VNOX_MAX_FILE_LINES:-300}"
MAX_FILES="${VNOX_MAX_FILES_PER_DIR:-4}"
MODE="${VNOX_STRUCTURE_MODE:-error}"
if [[ $MODE != warn && $MODE != error ]]; then
    echo 'invalid VNOX_STRUCTURE_MODE: expected warn or error' >&2
    exit 1
fi
if [[ ! $MAX =~ ^[1-9][0-9]*$ ]]; then
    echo 'invalid VNOX_MAX_FILE_LINES: expected a positive integer' >&2
    exit 1
fi
if [[ ! $MAX_FILES =~ ^[1-9][0-9]*$ ]]; then
    echo 'invalid VNOX_MAX_FILES_PER_DIR: expected a positive integer' >&2
    exit 1
fi
cd "${1:-$(dirname "$0")/..}"

status=0
declare -A counts=([lines]=0 [files]=0 [inline_tests]=0 [allow_reason]=0 [todo_link]=0)
declare -A directories=()

annotate() {
    local rule=$1 file=$2 line=$3 message=$4 location severity=warning
    counts[$rule]=$((counts[$rule] + 1))
    # GitHub workflow command property escaping (paths may contain punctuation).
    file=${file//%/%25}
    file=${file//$'\r'/%0D}
    file=${file//$'\n'/%0A}
    file=${file//:/%3A}
    file=${file//,/%2C}
    location="file=$file"
    [[ $line == 0 ]] || location+=",line=$line"
    message=${message//%/%25}
    message=${message//$'\r'/%0D}
    message=${message//$'\n'/%0A}
    if [[ $MODE == error ]]; then
        status=1
        severity=error
    fi
    printf '::%s %s::[%s] %s\n' "$severity" "$location" "$rule" "$message"
}

while IFS= read -r -d '' file; do
    file=${file#./}
    directory=$(dirname "$file")
    directories[$directory]=$(( ${directories[$directory]:-0} + 1 ))
    lines=$(awk 'END { print NR }' "$file")
    # Protocol schemas contribute to directory counts and source hygiene,
    # while the line limit applies to Rust and Slint files.
    if [[ $file == *.proto ]]; then
        lines=0
    fi
    if [ "$lines" -gt "$MAX" ]; then
        annotate lines "$file" 0 "$lines lines (max $MAX)"
    fi
    while IFS=$'\t' read -r rule line message; do
        annotate "$rule" "$file" "$line" "$message"
    done < <(perl - "$file" <<'PERL'
use strict;
use warnings;
my $file = shift;
open my $source, '<', $file or die "$file: $!";
local $/;
my $text = <$source> // '';
my $code = $text;
# Mask comments, char literals and quoted/raw strings, preserving offsets and newlines.
# A char literal must close after one character or escape, so lifetimes stay code.
# Structural checks then ignore examples inside comments and string literals.
$code =~ s{(//[^\n]*|/\*.*?\*/|'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|[^\n])|[^'\\\n])'|\br(\#*)".*?"\2|"(?:\\.|[^"\\])*")}{
    my $masked = $1;
    $masked =~ s/[^\n]/ /g;
    $masked;
}gse;
sub report {
    my ($rule, $offset, $message) = @_;
    my $line = 1 + (substr($text, 0, $offset) =~ tr/\n/\n/);
    print "$rule\t$line\t$message\n";
}
if ($file =~ /\.rs$/ && $file !~ m{(?:^|/)tests/}) {
    while ($code =~ /((?:\#\s*\[[^\]]*\]\s*)+)(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(?:r\#)?\w+\s*([;{])/sg) {
        my ($attributes, $delimiter, $offset) = ($1, $2, $-[0]);
        next unless $attributes =~ /\#\s*\[\s*cfg\s*\(\s*test\s*,?\s*\)\s*\]/s;
        if ($delimiter eq '{') {
            report('inline_tests', $offset, 'inline cfg(test) module in production; use an external test file');
        } elsif ($attributes !~ /\#\s*\[\s*path\s*=/s) {
            report('inline_tests', $offset, 'external cfg(test) module requires an explicit #[path] attribute');
        }
    }
}
while ($code =~ /\#\s*!?\s*\[\s*allow\s*\((.*?)\)\s*\]/sg) {
    my ($arguments, $offset) = ($1, $-[0]);
    if ($arguments !~ /\breason\s*=/) {
        report('allow_reason', $offset, 'allow attribute requires reason = "..."');
    }
}
my $line = 0;
for my $content (split /\n/, $text) {
    ++$line;
    if ($content =~ /\b(?:TODO|FIXME)\b/ && $content !~ /\([^\)\n]*\bTODO\.md(?:#[^\)\n]*)?\)/) {
        print "todo_link\t$line\tTODO/FIXME requires a link to TODO.md on the same line\n";
    }
}
PERL
    )
done < <(find . -type d \( -name .git -o -name target -o -name migrations -o -name assets -o -name deploy -o -name plugins \) -prune -o -type f \( -name '*.rs' -o -name '*.slint' -o -name '*.proto' \) -print0 | sort -z)

while IFS= read -r -d '' directory; do
    if [[ ${directories[$directory]} -gt $MAX_FILES ]]; then
        annotate files "$directory" 0 "${directories[$directory]} source files (max $MAX_FILES)"
    fi
done < <(for directory in "${!directories[@]}"; do printf '%s\0' "$directory"; done | sort -z)

printf 'Structure summary (mode=%s, max_lines=%s, max_files=%s): lines=%s files=%s inline_tests=%s allow_reason=%s todo_link=%s\n' \
    "$MODE" "$MAX" "$MAX_FILES" "${counts[lines]}" "${counts[files]}" \
    "${counts[inline_tests]}" "${counts[allow_reason]}" "${counts[todo_link]}"
exit "$status"
