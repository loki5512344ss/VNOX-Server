#!/usr/bin/env bash
# Behavioral fixtures for scripts/check-structure.sh; no repository files mutated.
set -euo pipefail
SCRIPT="$(cd "$(dirname "$0")/.." && pwd)/scripts/check-structure.sh"
FIXTURES=$(mktemp -d "${TMPDIR:-/tmp}/vnox-structure.XXXXXXXX")
trap 'rm -rf "$FIXTURES"' EXIT
passed=0
failed=0

check() {
    local name=$1 expected_status=$2 expected_output=$3
    shift 3
    local output status=0
    output=$(env -u VNOX_STRUCTURE_MODE -u VNOX_MAX_FILE_LINES -u VNOX_MAX_FILES_PER_DIR VNOX_MAX_FILES_PER_DIR=4 "$@" bash "$SCRIPT" "$FIXTURES/tree" 2>&1) || status=$?
    if [[ $status == "$expected_status" && $output == *"$expected_output"* ]]; then
        echo "ok - $name"
        passed=$((passed + 1))
    else
        printf 'not ok - %s (status %s, expected %s; missing %s)\n%s\n' "$name" "$status" "$expected_status" "$expected_output" "$output"
        failed=$((failed + 1))
    fi
}

reset_tree() {
    rm -rf "$FIXTURES/tree"
    mkdir -p "$FIXTURES/tree/src"
}

reset_tree
printf 'fn main() {}\n' > "$FIXTURES/tree/src/main.rs"
check clean_tree 0 'lines=0 files=0 inline_tests=0 allow_reason=0 todo_link=0'

for lines in 300 301; do
    reset_tree
    awk -v count="$lines" 'BEGIN { for (i=0; i<count; i++) print "// line" }' > "$FIXTURES/tree/src/long.rs"
    if [[ $lines == 300 ]]; then
        check line_boundary 0 'lines=0 '
    else
        check default_error 1 '::error file=src/long.rs'
        check explicit_warn 0 '::warning file=src/long.rs' VNOX_STRUCTURE_MODE=warn
        check error_mode 1 '::error file=src/long.rs' VNOX_STRUCTURE_MODE=error
        check line_counter 1 'lines=1 '
        check line_threshold_override 0 'lines=0 ' VNOX_MAX_FILE_LINES=301
    fi
done
reset_tree
printf '// first\n// no final newline' > "$FIXTURES/tree/src/last.rs"
check unterminated_line_count 1 'lines=1 ' VNOX_MAX_FILE_LINES=1 VNOX_STRUCTURE_MODE=error

reset_tree
for file in a.rs b.rs c.proto d.proto; do
    touch "$FIXTURES/tree/src/$file"
done
printf 'data\n' > "$FIXTURES/tree/src/data.tsv"
check directory_boundary_and_data 0 'files=0 '
touch "$FIXTURES/tree/src/e.rs"
check mixed_source_directory 1 'files=1 ' VNOX_STRUCTURE_MODE=error
check directory_threshold_override 0 'files=0 ' VNOX_MAX_FILES_PER_DIR=5

reset_tree
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#[cfg(
    test
)]
#[allow(dead_code, reason = "fixture")]
pub(crate) mod arbitrary_name
{
}
RS
check multiline_named_inline_tests 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
printf '#[cfg(test)] mod r#type {}\n' > "$FIXTURES/tree/src/main.rs"
check raw_identifier_inline_tests 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
printf '#[cfg(test,)] mod trailing_comma {}\n' > "$FIXTURES/tree/src/main.rs"
check cfg_trailing_comma 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
reset_tree
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#[cfg(test)]
#[path = "../tests/main.rs"]
mod external_tests;
// #[cfg(test)] mod commented_out {}
const EXAMPLE: &str = "#[cfg(test)] mod quoted {}";
RS
mkdir -p "$FIXTURES/tree/tests"
printf '#[cfg(test)] mod fixture {}\n' > "$FIXTURES/tree/tests/main.rs"
check external_tests_comments_and_strings 0 'inline_tests=0 '
printf '#[cfg(test)]\nmod external_tests;\n' > "$FIXTURES/tree/src/main.rs"
check external_tests_require_path 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#[path = "../tests/main.rs"]
#[cfg(
    test
)]
mod external_tests;
RS
check external_tests_path_before_cfg 0 'inline_tests=0 '
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#[cfg(test)]
// #[path = "../tests/main.rs"]
mod external_tests;
RS
check commented_path_is_not_an_attribute 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
reset_tree
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
const QUOTE: char = '"';
const EXAMPLE: &str = "#[allow(dead_code)] #[cfg(test)] mod quoted {}";
RS
check quote_char_does_not_expose_string_examples 0 'inline_tests=0 allow_reason=0' VNOX_STRUCTURE_MODE=error
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
const QUOTE: char = '"';
#[allow(dead_code)]
#[cfg(test)]
mod actual_tests {}
const AFTER: &str = "done";
RS
check quote_char_does_not_hide_attributes 1 'inline_tests=1 allow_reason=1' VNOX_STRUCTURE_MODE=error
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
fn borrowed<'a>(value: &'a str) -> &'a str { value }
const QUOTE: char = '\"';
const APOSTROPHE: char = '\'';
const NEWLINE: char = '\n';
const HEX: char = '\x22';
const UNICODE: char = '\u{22}';
#[allow(dead_code)]
#[cfg(test)]
mod actual_tests {}
RS
check char_escapes_do_not_mask_lifetimes_or_attributes 1 'inline_tests=1 allow_reason=1' VNOX_STRUCTURE_MODE=error
reset_tree
printf '#[cfg(test)] mod actual_tests {}\n' > "$FIXTURES/tree/src/tests.rs"
check src_tests_name_is_not_an_exemption 1 'inline_tests=1 ' VNOX_STRUCTURE_MODE=error
reset_tree
mkdir -p "$FIXTURES/tree/tests"
printf '#[cfg(test)] mod fixture {}\n' > "$FIXTURES/tree/tests/external.rs"
check tests_directory_is_exempt_from_inline_rule 0 'inline_tests=0 ' VNOX_STRUCTURE_MODE=error

reset_tree
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#![allow(dead_code)]
#[allow(
    unused_imports
)]
fn main() {}
RS
check inner_and_multiline_allow 1 'allow_reason=2 ' VNOX_STRUCTURE_MODE=error
check attribute_line_annotation 1 '::error file=src/main.rs,line=2::'
reset_tree
cat > "$FIXTURES/tree/src/main.rs" <<'RS'
#![allow(dead_code, reason = "fixture")]
#[allow(
    unused_imports,
    reason = "fixture"
)]
// #[allow(dead_code)]
fn main() {}
RS
check justified_allow 0 'allow_reason=0 '

reset_tree
printf '// TODO: resolve\n// FIXME: repair\n' > "$FIXTURES/tree/src/main.rs"
check unlinked_notes 1 'todo_link=2' VNOX_STRUCTURE_MODE=error
reset_tree
printf '// TODO (TODO.md): resolve\n// FIXME [issue](../TODO.md#entry): repair\n' > "$FIXTURES/tree/src/main.rs"
check linked_notes 0 'todo_link=0'

reset_tree
for dir in target migrations assets deploy plugins .git nested/target; do
    mkdir -p "$FIXTURES/tree/$dir"
    for file in a b c d e; do
        printf '#[allow(dead_code)]\n// TODO: excluded\n' > "$FIXTURES/tree/$dir/$file.rs"
    done
done
check excluded_directories 0 'lines=0 files=0 inline_tests=0 allow_reason=0 todo_link=0' VNOX_MAX_FILE_LINES=1
reset_tree
mkdir -p "$FIXTURES/tree/protocol"
printf '// FIXME: protocol debt\n' > "$FIXTURES/tree/protocol/schema.proto"
check protocol_notes 1 'todo_link=1' VNOX_STRUCTURE_MODE=error
check invalid_mode 1 'invalid VNOX_STRUCTURE_MODE' VNOX_STRUCTURE_MODE=typo
check invalid_line_threshold 1 'invalid VNOX_MAX_FILE_LINES' VNOX_MAX_FILE_LINES=abc
check invalid_directory_threshold 1 'invalid VNOX_MAX_FILES_PER_DIR' VNOX_MAX_FILES_PER_DIR=0

reset_tree
check empty_tree 0 'lines=0 files=0 inline_tests=0 allow_reason=0 todo_link=0'
printf 'TODO: documentation is outside source checks\n' > "$FIXTURES/tree/README.md"
printf 'FIXME: documentation is outside source checks\n' > "$FIXTURES/tree/TODO.md"
check documentation_is_excluded 0 'todo_link=0'
mkdir -p "$FIXTURES/tree/tests"
printf '#[allow(dead_code)]\n// TODO: test debt\n' > "$FIXTURES/tree/tests/main.rs"
check test_file_hygiene 1 'allow_reason=1 todo_link=1' VNOX_STRUCTURE_MODE=error
check test_file_line_limit 1 'lines=1 ' VNOX_MAX_FILE_LINES=1 VNOX_STRUCTURE_MODE=error
for file in a b c d; do touch "$FIXTURES/tree/tests/$file.rs"; done
check test_directory_limit 1 'files=1 ' VNOX_STRUCTURE_MODE=error

reset_tree
printf '// first\n// second\n' > "$FIXTURES/tree/src/ui.slint"
check slint_line_limit 1 'lines=1 ' VNOX_MAX_FILE_LINES=1 VNOX_STRUCTURE_MODE=error
printf '// TODO: ui debt\n' > "$FIXTURES/tree/src/ui.slint"
check slint_notes 1 'todo_link=1' VNOX_STRUCTURE_MODE=error
reset_tree
printf '// first\n// second\n' > "$FIXTURES/tree/src/schema.proto"
check protocol_has_no_line_limit 0 'lines=0 ' VNOX_MAX_FILE_LINES=1

reset_tree
printf '#[allow(dead_code)]\n' > "$FIXTURES/tree/src/space,colon:name.rs"
check escaped_annotation_path 1 '::error file=src/space%2Ccolon%3Aname.rs,line=1::' VNOX_STRUCTURE_MODE=error

printf 'Fixture tests: %s passed; %s failed\n' "$passed" "$failed"
[[ $failed == 0 ]]
