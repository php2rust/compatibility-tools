#!/usr/bin/env bash
# Record test vectors from real PHP (the oracle in oracle/, Docker) into the
# crates' tests/data/ files.
#
#   scripts/record.sh value        crates/php2rs-compatibility-tools/tests/value/data/{php,filter,parse_str,parse_url,loose_equals,http_build_query}.json
#   scripts/record.sh value-decode crates/php2rs-compatibility-tools/tests/value/data/{html_entity_decode,json_decode}.json
#   scripts/record.sh value-json   crates/php2rs-compatibility-tools/tests/value/data/json_encode.json
#   scripts/record.sh value-exception-codes crates/php2rs-compatibility-tools/tests/value/data/exception_codes.json
#   scripts/record.sh value-dates  crates/php2rs-compatibility-tools/tests/value/data/dates.json
#   scripts/record.sh value-array-access crates/php2rs-compatibility-tools/tests/value/data/array_access.json
#   scripts/record.sh value-array-iterator crates/php2rs-compatibility-tools/tests/value/data/array_iterator.json
#   scripts/record.sh value-version-compare crates/php2rs-compatibility-tools/tests/value/data/version_compare.json
#   scripts/record.sh value-named-zones crates/php2rs-compatibility-tools/tests/value/data/named_zones.json
#   scripts/record.sh value-streams crates/php2rs-compatibility-tools/tests/value/data/streams.json
#   scripts/record.sh value-stream-contexts crates/php2rs-compatibility-tools/tests/value/data/stream_contexts.json
#   scripts/record.sh value-stream-lines crates/php2rs-compatibility-tools/tests/value/data/stream_lines.json
#   scripts/record.sh value-stream-select crates/php2rs-compatibility-tools/tests/value/data/stream_select.json
#   scripts/record.sh value-args   crates/php2rs-compatibility-tools/tests/value/data/named_args.json
#   scripts/record.sh value-functions crates/php2rs-compatibility-tools/tests/value/data/functions.json
#   scripts/record.sh value-throwing-closures crates/php2rs-compatibility-tools/tests/value/data/throwing_closures.json
#   scripts/record.sh value-enums  crates/php2rs-compatibility-tools/tests/value/data/enums.json
#   scripts/record.sh value-spl    crates/php2rs-compatibility-tools/tests/value/data/spl.json
#   scripts/record.sh value-error-handler crates/php2rs-compatibility-tools/tests/value/data/error_handler.json
#   scripts/record.sh value-error-state crates/php2rs-compatibility-tools/tests/value/data/error_state.json
#   scripts/record.sh value-stream-wrappers crates/php2rs-compatibility-tools/tests/value/data/stream_wrappers.json
#   scripts/record.sh value-stream-files crates/php2rs-compatibility-tools/tests/value/data/stream_files.json
#   scripts/record.sh value-stream-reentry crates/php2rs-compatibility-tools/tests/value/data/stream_reentry.json
#   scripts/record.sh value-filter-more crates/php2rs-compatibility-tools/tests/value/data/filter_more.json
#   scripts/record.sh value-strip-tags crates/php2rs-compatibility-tools/tests/value/data/strip_tags.json
#   scripts/record.sh value-letters crates/php2rs-compatibility-tools/data/value/letters.tsv
#   scripts/record.sh value-filter-address crates/php2rs-compatibility-tools/tests/value/data/filter_address.json
#   scripts/record.sh value-magic-properties crates/php2rs-compatibility-tools/tests/value/data/magic_properties.json
#   scripts/record.sh value-serialize-refs crates/php2rs-compatibility-tools/tests/value/data/serialize_refs.json
#   scripts/record.sh value-serialize-refused crates/php2rs-compatibility-tools/tests/value/data/serialize_refused.json
#   scripts/record.sh value-reflection crates/php2rs-compatibility-tools/tests/value/data/reflection.json
#   scripts/record.sh value-mt-rand crates/php2rs-compatibility-tools/tests/value/data/mt_rand.json
#   scripts/record.sh value-hash-context crates/php2rs-compatibility-tools/tests/value/data/hash_context.json
#   scripts/record.sh value-deep-clone crates/php2rs-compatibility-tools/tests/value/data/deep_clone.json (the php-symfony service: the demo's vendor/)
#   scripts/record.sh date         crates/php2rs-compatibility-tools/tests/date/data/php_date.json, objects.json, intervals.json
#   scripts/record.sh date-list-identifiers  crates/php2rs-compatibility-tools/tests/date/data/list_identifiers.json, data/timezonedb.tsv
#   scripts/record.sh date-zones   crates/php2rs-compatibility-tools/tests/date/data/zones.json, data/abbreviations.tsv
#   scripts/record.sh date-zone-after crates/php2rs-compatibility-tools/tests/date/data/zone_after.json
#   scripts/record.sh date-year-after-time crates/php2rs-compatibility-tools/tests/date/data/year_after_time.json
#   scripts/record.sh date-texts   crates/php2rs-compatibility-tools/tests/date/data/date_texts.json
#   scripts/record.sh date-from-format crates/php2rs-compatibility-tools/tests/date/data/from_format.json
#   scripts/record.sh date-gap     crates/php2rs-compatibility-tools/tests/date/data/gap.json
#   scripts/record.sh date-relative crates/php2rs-compatibility-tools/tests/date/data/relative.json
#   scripts/record.sh date-period  crates/php2rs-compatibility-tools/tests/date/data/period.json
#   scripts/record.sh date-diff-objects crates/php2rs-compatibility-tools/tests/date/data/diff_objects.json
#   scripts/record.sh date-methods crates/php2rs-compatibility-tools/tests/date/data/methods.json
#   scripts/record.sh date-ranges  crates/php2rs-compatibility-tools/tests/date/data/date_ranges.json
#   scripts/record.sh intl         crates/php2rs-compatibility-tools/tests/intl/data/intl.json (the php-icu78 service: ICU 78.3)
#   scripts/record.sh intl-idn     crates/php2rs-compatibility-tools/tests/intl/data/idn.json (the php service: ICU 72.1)
#   scripts/record.sh intl-timezone-locale   crates/php2rs-compatibility-tools/tests/intl/data/timezone_locale.json, data/icu_timezone_ids.txt (php-icu78)
#   scripts/record.sh intl-format-number   crates/php2rs-compatibility-tools/tests/intl_format/data/number.json, data/number_*.tsv, data/currency_*.tsv (php-icu78)
#   scripts/record.sh intl-format-getters  crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json, data/date_actual.tsv, data/number_approximately.tsv (php-icu78)
#   scripts/record.sh intl-format-numbering crates/php2rs-compatibility-tools/tests/intl_format/data/numbering.json (NumberFormatter with @numbers=, and data/intl_format/numbering_*.tsv; php-icu78)
#   scripts/record.sh intl-format-number-patterns crates/php2rs-compatibility-tools/tests/intl_format/data/number_patterns.json (setPattern(), getPattern() and the SCIENTIFIC style, php-icu78)
#   scripts/record.sh intl-format-date     crates/php2rs-compatibility-tools/tests/intl_format/data/date.json, data/date_{patterns,gmt,names}.tsv (php-icu78)
#   scripts/record.sh intl-format-parse    crates/php2rs-compatibility-tools/tests/intl_format/data/parse.json (NumberFormatter::parse(), php-icu78)
#   scripts/record.sh intl-format-date-parse crates/php2rs-compatibility-tools/tests/intl_format/data/date_parse.json (IntlDateFormatter::parse(), php-icu78)
#   scripts/record.sh intl-format-date-parse-lenient crates/php2rs-compatibility-tools/tests/intl_format/data/date_parse_lenient.json (parse() of a lenient formatter, random texts, php-icu78)
#   scripts/record.sh intl-format-date-relative crates/php2rs-compatibility-tools/tests/intl_format/data/date_relative.json (the RELATIVE_* date types, php-icu78)
#   scripts/record.sh intl-format-date-relative-parse crates/php2rs-compatibility-tools/tests/intl_format/data/date_relative_parse.json (parse() with the RELATIVE_* date types, php-icu78)
#   scripts/record.sh intl-format-date-setters crates/php2rs-compatibility-tools/tests/intl_format/data/date_setters.json (IntlDateFormatter setters, php-icu78)
#   scripts/record.sh intl-format-date-julian crates/php2rs-compatibility-tools/tests/intl_format/data/date_julian.json (format() before 1582 with ICU's default calendar, php-icu78)
#   scripts/record.sh intl-format-date-proleptic crates/php2rs-compatibility-tools/tests/intl_format/data/date_proleptic.json (format() before 1582, php-icu78)
#   scripts/record.sh intl-format-date-roc crates/php2rs-compatibility-tools/tests/intl_format/data/date_roc.json (the roc calendar, php-icu78)
#   scripts/record.sh intl-format-time-zone crates/php2rs-compatibility-tools/tests/intl_format/data/time_zone.json (IntlTimeZone rules, IntlCalendar getters, php-icu78)
#   scripts/record.sh intl-format-message crates/php2rs-compatibility-tools/tests/intl_format/data/message_formatter.json (MessageFormatter, php-icu78)
#   scripts/record.sh dom          crates/php2rs-compatibility-tools/tests/dom/data/parse.json
#   scripts/record.sh dom-schema   crates/php2rs-compatibility-tools/tests/dom/data/schema.json
#   scripts/record.sh dom-all-extension crates/php2rs-compatibility-tools/tests/dom/data/schema_all_extension.json
#   scripts/record.sh dom-include crates/php2rs-compatibility-tools/tests/dom/data/schema_include.json
#   scripts/record.sh dom-integer  crates/php2rs-compatibility-tools/tests/dom/data/schema_{integer,int,non_negative_integer}.json
#   scripts/record.sh dom-modern   crates/php2rs-compatibility-tools/tests/dom/data/modern.json
#   scripts/record.sh dom-html     crates/php2rs-compatibility-tools/tests/dom_html/data/load_html.json
#   scripts/record.sh dom-html-bytes crates/php2rs-compatibility-tools/tests/dom_html/data/attribute_bytes.json
#   scripts/record.sh dom-html-depth crates/php2rs-compatibility-tools/tests/dom_html/data/depth.json
#   scripts/record.sh dom-html-encodings crates/php2rs-compatibility-tools/tests/dom_html/data/encodings.json
#   scripts/record.sh dom-charsets crates/php2rs-compatibility-tools/tests/dom/data/charsets.json (and data/dom/charsets.tsv)
#   scripts/record.sh hash crates/php2rs-compatibility-tools/tests/hash/data/hash.json
#   scripts/record.sh regex-offset crates/php2rs-compatibility-tools/tests/regex/data/offset.json
#   scripts/record.sh regex-match-all crates/php2rs-compatibility-tools/tests/regex/data/match_all.json
#   scripts/record.sh regex-replace crates/php2rs-compatibility-tools/tests/regex/data/replace.json
#   scripts/record.sh regex-backtrack-limit crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit.json
#   scripts/record.sh regex-backtrack-limit-held-out crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit_held_out.json
#   scripts/record.sh regex-more-syntax crates/php2rs-compatibility-tools/tests/regex/data/more_syntax.json
#   scripts/record.sh regex-long-subject crates/php2rs-compatibility-tools/tests/regex/data/long_subject.json
#   scripts/record.sh regex-groups-and-classes crates/php2rs-compatibility-tools/tests/regex/data/groups_and_classes.json
#   scripts/record.sh curl         crates/php2rs-compatibility-tools/tests/curl/data/{constants,setopt,replay}.json, src/constants.rs (the php-curl service: libcurl 8.22.0)
#   scripts/record.sh http-stream  crates/php2rs-compatibility-tools/tests/http_stream/data/{http_stream,ciphers}.json
#   scripts/record.sh all          all of the above
#
# The dom targets also read Symfony's XML test fixtures and call Symfony's
# XmlUtils and XliffUtils, so they need a symfony-rs checkout (with
# upstream/ fetched) and a symfony/demo checkout with vendor/ installed. See
# oracle/compose.yaml for the paths. Each helper builds its image first, with
# the build log on stderr, so a missing image does not end up in the output.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
export MSYS_NO_PATHCONV=1

oracle() { docker compose -f oracle/compose.yaml build php >&2 && docker compose -f oracle/compose.yaml run --rm -T php "$@"; }
oracle_icu78() { docker compose -f oracle/compose.yaml build php-icu78 >&2 && docker compose -f oracle/compose.yaml run --rm -T php-icu78 "$@"; }
oracle_symfony() { docker compose -f oracle/compose.yaml build php-symfony >&2 && docker compose -f oracle/compose.yaml run --rm -T php-symfony "$@"; }
oracle_curl() { docker compose -f oracle/compose.yaml build php-curl >&2 && docker compose -f oracle/compose.yaml run --rm -T php-curl "$@"; }

# record RUNNER RECORDER OUT CHECK: run RECORDER, check the JSON with the
# Python expression CHECK (d is the decoded document), then move it to OUT.
record() {
    local runner=$1 recorder=$2 out=$3 check=$4 tmp
    mkdir -p oracle/out "$(dirname "$out")"
    tmp=$(mktemp -p oracle/out)
    "$runner" "oracle/recorders/$recorder" > "$tmp"
    python -c "import json,sys; d=json.load(open(sys.argv[1], encoding='utf-8')); print($check)" "$tmp"
    mv "$tmp" "$out"
    echo "written to $out"
}

value_dir=crates/php2rs-compatibility-tools/tests/value/data
dom_dir=crates/php2rs-compatibility-tools/tests/dom/data

value() {
    record oracle php_value.php "$value_dir/php.json" '"PHP value vectors"'
    record oracle filter_var.php "$value_dir/filter.json" 'len(d["cases"]), "filter_var() cases"'
    record oracle php_value_parse_str.php "$value_dir/parse_str.json" 'len(d), "parse_str() cases"'
    record oracle php_value_parse_url.php "$value_dir/parse_url.json" 'len(d), "parse_url() cases"'
    record oracle php_value_loose_equals.php "$value_dir/loose_equals.json" 'len(d), "== pairs"'
    record oracle php_value_http_build_query.php "$value_dir/http_build_query.json" 'len(d), "http_build_query() cases"'
}

value_decode() {
    record oracle php_value_html_entity_decode.php "$value_dir/html_entity_decode.json" 'len(d), "html_entity_decode() cases"'
    record oracle php_value_json_decode.php "$value_dir/json_decode.json" 'len(d), "json_decode() cases"'
}

value_version_compare() {
    record oracle php_value_version_compare.php "$value_dir/version_compare.json" 'len(d), "version_compare() pairs"'
}

value_array_access() {
    record oracle php_value_array_access.php "$value_dir/array_access.json" 'len(d["cases"]), "ArrayObject/ArrayIterator offsets"'
}

value_array_iterator() {
    record oracle php_value_array_iterator.php "$value_dir/array_iterator.json" 'len(d["cases"]), "ArrayIterator/ArrayObject call sequences"'
}

value_args() {
    record oracle php_value_named_args.php "$value_dir/named_args.json" 'len(d), "argument bindings"'
}

value_json() {
    record oracle php_value_json.php "$value_dir/json_encode.json" 'len(d["encode"]), "json_encode() calls,", len(d["decode"]), "json_decode() calls"'
}

value_json_recursion() {
    record oracle php_value_json_recursion.php "$value_dir/json_recursion.json" 'len(d["encode"]), "json_encode() calls on cycles"'
}

value_dates() {
    record oracle php_value_dates.php "$value_dir/dates.json" '"date vectors"'
}

value_named_zones() {
    record oracle php_value_named_zones.php "$value_dir/named_zones.json" 'len(d["construct"]), "constructor cases,", len(d["default"]), "default-zone cases"'
}

value_streams() {
    record oracle php_value_streams.php "$value_dir/streams.json" 'len(d["streams"]), "stream scripts,", len(d["values"]), "resource values"'
}

value_stream_select() {
    record oracle php_value_stream_select.php "$value_dir/stream_select.json" 'len(d["cases"]), "stream_select() calls"'
}

value_stream_lines() {
    record oracle php_value_stream_lines.php "$value_dir/stream_lines.json" 'len(d["cases"]), "stream line cases"'
}

value_stream_contexts() {
    record oracle php_value_stream_contexts.php "$value_dir/stream_contexts.json" 'len(d), "stream context cases"'
}

value_format_hour() {
    record oracle php_value_format_hour.php "$value_dir/format_hour.json" 'len(d), "hour format cases"'
}

value_filter_more() {
    record oracle filter_var_more.php "$value_dir/filter_more.json" 'len(d), "cases of every filter"'
}

value_strip_tags() {
    record oracle php_value_strip_tags.php "$value_dir/strip_tags.json" 'len(d), "strip_tags() cases"'
}

value_letters() {
    local out=crates/php2rs-compatibility-tools/data/value/letters.tsv
    oracle oracle/recorders/php_value_letters.php > "$out"
    echo "written to $out"
}

value_filter_address() {
    record oracle filter_var_address.php "$value_dir/filter_address.json" 'len(d), "filter_var() address cases"'
}

value_stream_wrappers() {
    record oracle php_value_stream_wrappers.php "$value_dir/stream_wrappers.json" 'len(d["sequences"]) + len(d["sizes"]), "stream wrapper sequences"'
}

value_stream_files() {
    record oracle php_value_stream_files.php "$value_dir/stream_files.json" 'len(d["named"]) + len(d["copies"]), "calls with names of stream wrappers and copies"'
}

value_stream_reentry() {
    record oracle php_value_stream_reentry.php "$value_dir/stream_reentry.json" 'len(d), "streams used inside their own calls"'
}

value_error_state() {
    record oracle php_value_error_state.php "$value_dir/error_state.json" 'len(d["scenarios"]), "error state scenarios"'
}

value_error_handler() {
    record oracle php_value_error_handler.php "$value_dir/error_handler.json" 'len(d["cases"]), "error handler cases"'
}

value_magic_properties() {
    record oracle php_value_magic_properties.php "$value_dir/magic_properties.json" 'len(d), "property reads"'
}

value_exception_codes() {
    record oracle php_value_exception_codes.php "$value_dir/exception_codes.json" 'len(d), "exception codes"'
}

value_exception_chain() {
    record oracle php_value_exception_chain.php "$value_dir/exception_chain.json" 'len(d), "exception chains"'
}

value_throwing_closures() {
    record oracle php_value_throwing_closures.php "$value_dir/throwing_closures.json" 'len(d["filter"]), "closures that throw"'
}

value_spl() {
    record oracle php_value_spl.php "$value_dir/spl.json" 'len(d["dllist"]) + len(d["object_storage"]), "SPL cases"'
}

value_mt_rand() {
    record oracle php_value_mt_rand.php "$value_dir/mt_rand.json" 'len(d), "seeds"'
}

value_hash_context() {
    record oracle php_value_hash_context.php "$value_dir/hash_context.json" 'len(d["cases"]), "hash context cases"'
}

value_iteration() {
    record oracle php_value_iteration.php "$value_dir/iteration.json" 'len(d), "iteration cases"'
}

value_sprintf_g() {
    record oracle php_value_sprintf_g.php "$value_dir/sprintf_g.json" 'len(d), "%g conversions"'
}

value_lazy_properties() {
    record oracle php_value_lazy_properties.php "$value_dir/lazy_properties.json" 'len(d), "lazy-property steps"'
}

value_functions() {
    record oracle php_value_functions.php "$value_dir/functions.json" 'len(d["arrays"]), "array calls,", len(d["round"]), "round() calls,", len(d["arguments"]), "argument types"'
}

value_round_modes() {
    record oracle php_value_round_modes.php "$value_dir/round_modes.json" 'len(d["cases"]), "numbers with each rounding mode"'
}

value_text_functions() {
    record oracle php_value_text_functions.php "$value_dir/text_functions.json" 'len(d["str_replace"]), "str_replace() calls,", len(d["trim"]), "trim() calls,", len(d["htmlspecialchars"]), "htmlspecialchars() calls"'
}

value_enums() {
    record oracle php_value_enums.php "$value_dir/enums.json" 'len(d["cases"]), "enum cases"'
}

value_date_interval() {
    record oracle php_value_date_interval.php "$value_dir/date_interval.json" 'len(d["cases"]), "durations"'
}
value_var_dump() {
    record oracle php_value_var_dump.php "$value_dir/var_dump.json" 'len(d["cases"]), "var_dump() calls"'
}

value_reflection() {
    record oracle php_value_reflection.php "$value_dir/reflection.json" 'len(d["types"]), "declared types,", len(d["cases"]), "engine cases"'
}

value_serialize_refs() {
    record oracle php_value_serialize_refs.php "$value_dir/serialize_refs.json" 'len(d["cases"]), "serialize() cases"'
}

value_serialize_refused() {
    record oracle php_value_serialize_refused.php "$value_dir/serialize_refused.json" 'len(d["cases"]), "refused serialize() cases"'
}

value_htmlspecialchars_once() {
    record oracle php_value_htmlspecialchars_once.php "$value_dir/htmlspecialchars_once.json" 'len(d), "htmlspecialchars() cases"'
}

value_base64_strict() {
    record oracle php_value_base64_strict.php "$value_dir/base64_strict.json" 'len(d["cases"]), "base64_decode() strict cases"'
}

hash_functions() {
    record oracle php_hash.php crates/php2rs-compatibility-tools/tests/hash/data/hash.json 'len(d["hash"]), "lengths,", len(d["hmac"]), "hash_hmac(),", len(d["parts"]), "in parts,", len(d["names"]), "names"'
}

regex_offset() {
    record oracle php_regex_offset.php crates/php2rs-compatibility-tools/tests/regex/data/offset.json 'len(d["cases"]), "preg_match() offset cases"'
}

regex_replace() {
    record oracle php_regex_replace.php crates/php2rs-compatibility-tools/tests/regex/data/replace.json 'len(d["cases"]), "preg_replace() cases"'
}

regex_match_all() {
    record oracle php_regex_match_all.php crates/php2rs-compatibility-tools/tests/regex/data/match_all.json 'len(d["cases"]), "preg_match_all() cases"'
}

regex_backtrack_limit() {
    record oracle php_regex_backtrack_limit.php crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit.json 'len(d["cases"]), "pcre.backtrack_limit cases"'
}

regex_backtrack_limit_held_out() {
    record oracle php_regex_backtrack_limit_held_out.php crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit_held_out.json 'len(d["cases"]), "held-out pcre.backtrack_limit cases"'
}

regex_more_syntax() {
    record oracle php_regex_more_syntax.php crates/php2rs-compatibility-tools/tests/regex/data/more_syntax.json 'len(d["cases"]), "searches with more syntax"'
}

regex_long_subject() {
    record oracle php_regex_long_subject.php crates/php2rs-compatibility-tools/tests/regex/data/long_subject.json 'len(d["cases"]), "searches through long subjects"'
}

regex_groups_and_classes() {
    record oracle php_regex_groups_and_classes.php crates/php2rs-compatibility-tools/tests/regex/data/groups_and_classes.json 'len(d["cases"]), "searches,", len(d["classes"]), "POSIX classes"'
}

value_unserialize_options() {
    record oracle php_value_unserialize_options.php "$value_dir/unserialize_options.json" 'len(d["cases"]), "unserialize() cases"'
}

value_deep_clone() {
    record oracle_symfony php_value_deep_clone.php "$value_dir/deep_clone.json" 'len(d["cases"]), "DeepCloner cases"'
}

intl() {
    record oracle_icu78 php_intl.php crates/php2rs-compatibility-tools/tests/intl/data/intl.json 'd["icu"], "ICU,", len(d["parse"]), "locale_parse() cases,", len(d["asort"]), "collators"'
}

intl_idn() {
    record oracle intl_idn.php crates/php2rs-compatibility-tools/tests/intl/data/idn.json 'd["icu"], "ICU,", len(d["cases"]), "idn_to_ascii()/idn_to_utf8() cases"'
}

php_date() {
    record oracle php_date.php crates/php2rs-compatibility-tools/tests/date/data/php_date.json 'len(d["parse"]), "date texts,", len(d["modify"]), "modify() calls"'
    record oracle php_date_objects.php crates/php2rs-compatibility-tools/tests/date/data/objects.json 'len(d["compare"]), "date comparisons"'
    record oracle php_date_intervals.php crates/php2rs-compatibility-tools/tests/date/data/intervals.json 'len(d["shift"]), "add()/sub() cases,", len(d["diff"]), "diff() cases"'
}

date_list_identifiers() {
    record oracle php_date_list_identifiers.php crates/php2rs-compatibility-tools/tests/date/data/list_identifiers.json 'd["version"], len(d["all_with_bc"]), "identifiers,", len(d["countries"]), "countries"'
    python scripts/timezonedb_tsv.py crates/php2rs-compatibility-tools/tests/date/data/list_identifiers.json crates/php2rs-compatibility-tools/data/date/timezonedb.tsv
}

date_zones() {
    record oracle php_date_zones.php crates/php2rs-compatibility-tools/tests/date/data/zones.json 'len(d["abbreviations"]), "abbreviations,", len(d["parse"]), "texts,", len(d["transitions"]), "getTransitions() calls"'
    python scripts/abbreviations_tsv.py crates/php2rs-compatibility-tools/tests/date/data/zones.json crates/php2rs-compatibility-tools/data/date/abbreviations.tsv
}

date_zone_after() {
    record oracle php_date_zone_after.php crates/php2rs-compatibility-tools/tests/date/data/zone_after.json 'len(d), "zone corrections after other texts"'
}

date_year_after_time() {
    record oracle php_date_year_after_time.php crates/php2rs-compatibility-tools/tests/date/data/year_after_time.json 'len(d), "texts with a year after a time"'
}

date_texts() {
    record oracle php_date_texts.php crates/php2rs-compatibility-tools/tests/date/data/date_texts.json 'len(d["texts"]), "date texts"'
}

date_from_format() {
    record oracle php_date_from_format.php crates/php2rs-compatibility-tools/tests/date/data/from_format.json 'len(d["cases"]), "createFromFormat() calls"'
}

date_gap() {
    record oracle php_date_gap.php crates/php2rs-compatibility-tools/tests/date/data/gap.json 'len(d["gaps"]), "dates in or near a gap"'
}

date_signed_year() {
    record oracle php_date_signed_year.php crates/php2rs-compatibility-tools/tests/date/data/signed_year.json 'len(d), "dates with a signed year"'
}

date_relative() {
    record oracle php_date_relative.php crates/php2rs-compatibility-tools/tests/date/data/relative.json 'len(d["parse"]), "createFromDateString() texts,", len(d["period"]), "DatePeriod runs,", len(d["iso_period"]), "ISO DatePeriod runs"'
}

date_period() {
    record oracle php_date_period.php crates/php2rs-compatibility-tools/tests/date/data/period.json 'len(d["construct"]), "DatePeriod constructions"'
}

date_ranges() {
    record oracle php_date_ranges.php crates/php2rs-compatibility-tools/tests/date/data/date_ranges.json 'len(d["grids"]), "grids and", len(d["texts"]), "date texts"'
}

date_methods() {
    record oracle php_date_methods.php crates/php2rs-compatibility-tools/tests/date/data/methods.json 'len(d), "chains of calls"'
}

date_diff_objects() {
    record oracle php_date_diff_objects.php crates/php2rs-compatibility-tools/tests/date/data/diff_objects.json 'len(d), "diff() intervals"'
}

intl_timezone_locale() {
    record oracle_icu78 php_intl_timezone_locale.php crates/php2rs-compatibility-tools/tests/intl/data/timezone_locale.json 'len(d["time_zone_ids"]), "ICU zones,", len(d["create_time_zone"]), "createTimeZone() cases,", len(d["canonicalize"]), "canonicalize() cases"'
    python scripts/icu_timezone_ids.py crates/php2rs-compatibility-tools/tests/intl/data/timezone_locale.json crates/php2rs-compatibility-tools/data/intl/icu_timezone_ids.txt
}

intl_format_dir=crates/php2rs-compatibility-tools/tests/intl_format/data
intl_format_number() {
    record oracle_icu78 intl_format_number.php "$intl_format_dir/number.json" 'len(d["locales"]), "locales"'
    python scripts/intl_format_number_data.py
}

intl_format_number_patterns() {
    record oracle_icu78 intl_format_number_patterns.php "$intl_format_dir/number_patterns.json" 'len(d["patterns"]), "patterns,", len(d["steps"]), "formatters with setters"'
}

intl_format_numbering() {
    record oracle_icu78 intl_format_numbering.php "$intl_format_dir/numbering.json" 'len(d["systems"]), "numbering systems,", len(d["sums"]), "locales"'
    python scripts/intl_format_numbering.py
}

intl_format_getters() {
    record oracle_icu78 intl_format_getters.php "$intl_format_dir/getters.json" 'len(d), "groups"'
    python scripts/intl_format_date_actual.py
    python scripts/intl_format_approximately.py
}

intl_format_message() {
    python scripts/intl_message_formatter_cases.py
    record oracle_icu78 intl_message_formatter.php "$intl_format_dir/message_formatter.json" 'len(d["cases"]), "cases"'
}

intl_format_time_zone() {
    record oracle_icu78 intl_format_time_zone.php "$intl_format_dir/time_zone.json" 'len(d["zones"]), "zone cases,", len(d["in_daylight_time"]), "inDaylightTime() cases"'
}

intl_format_date() {
    record oracle_icu78 intl_format_date.php "$intl_format_dir/date.json" 'len(d), "groups"'
    python scripts/intl_format_date_patterns.py
}

intl_format_parse() {
    record oracle_icu78 intl_format_parse.php "$intl_format_dir/parse.json" 'd["icu"], "ICU,", len(d["numbers"]), "locales,", sum(len(r["texts"]) for r in d["numbers"]), "texts"'
}

intl_format_date_parse() {
    record oracle_icu78 intl_format_date_parse.php "$intl_format_dir/date_parse.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters,", sum(len(c["answers"]) for c in d["cases"]), "texts"'
}

intl_format_date_parse_lenient() {
    record oracle_icu78 intl_format_date_parse_lenient.php "$intl_format_dir/date_parse_lenient.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters,", sum(len(c["answers"]) for c in d["cases"]), "texts"'
}

intl_format_date_relative() {
    record oracle_icu78 intl_format_date_relative.php "$intl_format_dir/date_relative.json" 'len(d["locales"]), "locales,", len(d["zones"]) + len(d["absolute"]), "texts"'
    python scripts/intl_format_date_relative.py
}

intl_format_date_relative_parse() {
    record oracle_icu78 intl_format_date_relative_parse.php "$intl_format_dir/date_relative_parse.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters,", sum(len(c["answers"]) for c in d["cases"]), "texts"'
}

intl_format_date_setters() {
    record oracle_icu78 intl_format_date_setters.php "$intl_format_dir/date_setters.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters"'
}

intl_format_date_julian() {
    record oracle_icu78 intl_format_date_julian.php "$intl_format_dir/date_julian.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters"'
}

intl_format_date_proleptic() {
    record oracle_icu78 intl_format_date_proleptic.php "$intl_format_dir/date_proleptic.json" 'd["icu"], "ICU,", len(d["cases"]), "formatters"'
}

intl_format_date_roc() {
    record oracle_icu78 intl_format_date_roc.php "$intl_format_dir/date_roc.json" 'd["icu"], "ICU,", len(d["format"]), "format and", len(d["parse"]), "parse formatters"'
}

dom() {
    record oracle_symfony php_dom_parse.php "$dom_dir/parse.json" '"DOMDocument::loadXML() answers"'
}

dom_modern() {
    record oracle php_dom_modern.php "$dom_dir/modern.json" 'd["php"], "libxml", d["libxml"] + ",", len(d["cases"]), "Dom\\XMLDocument cases"'
}

dom_html() {
    record oracle php_dom_html.php crates/php2rs-compatibility-tools/tests/dom_html/data/load_html.json 'len(d["ascii"]), "loadHTML() inputs"'
}

dom_html_bytes() {
    record oracle php_dom_html_bytes.php crates/php2rs-compatibility-tools/tests/dom_html/data/attribute_bytes.json 'len(d), "attribute byte cases"'
}

dom_html_depth() {
    record oracle php_dom_html_depth.php crates/php2rs-compatibility-tools/tests/dom_html/data/depth.json 'len(d["cases"]), "deeply nested documents"'
}

dom_charsets() {
    record oracle php_dom_charsets.php crates/php2rs-compatibility-tools/tests/dom/data/charsets.json 'len(d["tables"]), "charsets,", len(d["other"]) + len(d["icu"]), "other names,", len(d["documents"]), "documents"'
    python scripts/dom_charsets.py
}

dom_html_encodings() {
    record oracle php_dom_html_encodings.php crates/php2rs-compatibility-tools/tests/dom_html/data/encodings.json 'len(d["bytes"]), "charsets"'
}

dom_token() {
    record oracle php_dom_schema_token.php "$dom_dir/schema_token.json" 'len(d["cases"]), "xs:token cases"'
}

dom_extension() {
    record oracle php_dom_schema_extension.php "$dom_dir/schema_extension.json" 'len(d["cases"]), "complexContent extension cases"'
}

dom_all_extension() {
    record oracle php_dom_schema_all_extension.php "$dom_dir/schema_all_extension.json" 'len(d["cases"]), "xs:all and extension cases"'
}

dom_include() {
    record oracle php_dom_schema_include.php "$dom_dir/schema_include.json" 'len(d["cases"]), "xs:include cases"'
}

dom_namechar() {
    record oracle php_dom_schema_namechar.php "$dom_dir/schema_namechar.json" 'len(d["cases"]), "XML name-character pattern cases"'
}

dom_integer() {
    record oracle php_dom_schema_integer.php "$dom_dir/schema_integer.json" 'len(d["cases"]), "xs:integer cases"'
    record oracle php_dom_schema_int.php "$dom_dir/schema_int.json" 'len(d["cases"]), "xs:int cases"'
    record oracle php_dom_schema_non_negative_integer.php "$dom_dir/schema_non_negative_integer.json" 'len(d["cases"]), "xs:nonNegativeInteger cases"'
}

dom_length() {
    record oracle php_dom_schema_length.php "$dom_dir/schema_length.json" 'len(d["cases"]), "minLength/maxLength cases"'
}

dom_boolean() {
    record oracle php_dom_schema_boolean.php "$dom_dir/schema_boolean.json" 'len(d["cases"]), "xs:boolean cases"'
}

dom_nested_choice() {
    record oracle php_dom_schema_nested_choice.php "$dom_dir/schema_nested_choice.json" 'len(d["cases"]), "nested choice cases"'
}

dom_schema() {
    record oracle_symfony php_dom_schema.php "$dom_dir/schema.json" '"DOMDocument::schemaValidateSource() answers"'
}

http_stream() {
    record oracle php_http_stream.php crates/php2rs-compatibility-tools/tests/http_stream/data/http_stream.json 'len(d["cases"]), "scripts"'
    record oracle php_openssl_ciphers.php crates/php2rs-compatibility-tools/tests/http_stream/data/ciphers.json 'len(d["cases"]), "cipher lists"'
}

curl() {
    local dir=crates/php2rs-compatibility-tools/tests/curl/data
    record oracle_curl php_curl_constants.php "$dir/constants.json" 'len(d["constants"]), "constants"'
    python scripts/curl_constants.py
    record oracle_curl php_curl_setopt.php "$dir/setopt.json" 'sum(len(g["options"]) for g in d), "options"'
    record oracle_curl php_curl.php "$dir/replay.json" 'len(d["cases"]), "scripts"'
}

case "${1:-}" in
    value) value ;;
    value-decode) value_decode ;;
    value-json) value_json ;;
    value-json-recursion) value_json_recursion ;;
    value-dates) value_dates ;;
    value-array-access) value_array_access ;;
    value-array-iterator) value_array_iterator ;;
    value-version-compare) value_version_compare ;;
    value-named-zones) value_named_zones ;;
    value-streams) value_streams ;;
    value-stream-contexts) value_stream_contexts ;;
    value-stream-lines) value_stream_lines ;;
    value-stream-select) value_stream_select ;;
    value-format-hour) value_format_hour ;;
    value-exception-codes) value_exception_codes ;;
    value-exception-chain) value_exception_chain ;;
    value-throwing-closures) value_throwing_closures ;;
    value-iteration) value_iteration ;;
    value-mt-rand) value_mt_rand ;;
    value-hash-context) value_hash_context ;;
    value-spl) value_spl ;;
    value-sprintf-g) value_sprintf_g ;;
    value-error-handler) value_error_handler ;;
    value-error-state) value_error_state ;;
    value-stream-wrappers) value_stream_wrappers ;;
    value-stream-files) value_stream_files ;;
    value-stream-reentry) value_stream_reentry ;;
    value-filter-more) value_filter_more ;;
    value-strip-tags) value_strip_tags ;;
    value-letters) value_letters ;;
    value-filter-address) value_filter_address ;;
    value-magic-properties) value_magic_properties ;;
    value-args) value_args ;;
    value-functions) value_functions ;;
    value-round-modes) value_round_modes ;;
    value-text-functions) value_text_functions ;;
    value-enums) value_enums ;;
    value-serialize-refs) value_serialize_refs ;;
    value-serialize-refused) value_serialize_refused ;;
    value-unserialize-options) value_unserialize_options ;;
    value-base64-strict) value_base64_strict ;;
    value-htmlspecialchars-once) value_htmlspecialchars_once ;;
    hash) hash_functions ;;
    regex-offset) regex_offset ;;
    regex-more-syntax) regex_more_syntax ;;
    regex-match-all) regex_match_all ;;
    regex-replace) regex_replace ;;
    regex-backtrack-limit) regex_backtrack_limit ;;
    regex-backtrack-limit-held-out) regex_backtrack_limit_held_out ;;
    regex-long-subject) regex_long_subject ;;
    regex-groups-and-classes) regex_groups_and_classes ;;
    value-reflection) value_reflection ;;
    value-lazy-properties) value_lazy_properties ;;
    value-date-interval) value_date_interval ;;
    value-var-dump) value_var_dump ;;
    value-deep-clone) value_deep_clone ;;
    date) php_date ;;
    date-list-identifiers) date_list_identifiers ;;
    date-zones) date_zones ;;
    date-zone-after) date_zone_after ;;
    date-year-after-time) date_year_after_time ;;
    date-signed-year) date_signed_year ;;
    date-texts) date_texts ;;
    date-from-format) date_from_format ;;
    date-gap) date_gap ;;
    date-relative) date_relative ;;
    date-period) date_period ;;
    date-diff-objects) date_diff_objects ;;
    date-methods) date_methods ;;
    date-ranges) date_ranges ;;
    intl-timezone-locale) intl_timezone_locale ;;
    intl) intl ;;
    intl-idn) intl_idn ;;
    intl-format-number) intl_format_number ;;
    intl-format-number-patterns) intl_format_number_patterns ;;
    intl-format-getters) intl_format_getters ;;
    intl-format-numbering) intl_format_numbering ;;
    intl-format-date) intl_format_date ;;
    intl-format-time-zone) intl_format_time_zone ;;
    intl-format-message) intl_format_message ;;
    intl-format-parse) intl_format_parse ;;
    intl-format-date-parse) intl_format_date_parse ;;
    intl-format-date-parse-lenient) intl_format_date_parse_lenient ;;
    intl-format-date-relative) intl_format_date_relative ;;
    intl-format-date-relative-parse) intl_format_date_relative_parse ;;
    intl-format-date-setters) intl_format_date_setters ;;
    intl-format-date-julian) intl_format_date_julian ;;
    intl-format-date-proleptic) intl_format_date_proleptic ;;
    intl-format-date-roc) intl_format_date_roc ;;
    dom) dom ;;
    dom-modern) dom_modern ;;
    dom-html) dom_html ;;
    dom-html-bytes) dom_html_bytes ;;
    dom-html-depth) dom_html_depth ;;
    dom-html-encodings) dom_html_encodings ;;
    dom-charsets) dom_charsets ;;
    dom-schema) dom_schema ;;
    dom-token) dom_token ;;
    dom-extension) dom_extension ;;
    dom-all-extension) dom_all_extension ;;
    dom-include) dom_include ;;
    dom-namechar) dom_namechar ;;
    dom-integer) dom_integer ;;
    dom-length) dom_length ;;
    dom-boolean) dom_boolean ;;
    dom-nested-choice) dom_nested_choice ;;
    curl) curl ;;
    http-stream) http_stream ;;
    all) value; value_array_access; value_array_iterator; value_decode; value_json; value_json_recursion; value_dates; value_named_zones; value_streams; value_stream_contexts; value_stream_wrappers; value_stream_files; value_stream_reentry; value_format_hour; value_exception_codes; value_exception_chain; value_iteration; value_mt_rand; value_hash_context; value_spl; value_sprintf_g; value_error_handler; value_error_state; value_filter_more; value_strip_tags; value_letters; value_filter_address; value_magic_properties; value_args; value_functions; value_round_modes; value_enums; value_lazy_properties; value_date_interval; value_var_dump; value_serialize_refs; value_unserialize_options; value_base64_strict; value_htmlspecialchars_once; hash_functions; regex_offset; regex_match_all; regex_replace; regex_backtrack_limit; regex_backtrack_limit_held_out; regex_long_subject; regex_groups_and_classes; value_reflection; value_deep_clone; php_date; date_list_identifiers; date_zones; date_zone_after; date_year_after_time; date_signed_year; date_texts; date_from_format; date_gap; date_relative; date_period; date_methods; date_diff_objects; date_ranges; intl; intl_idn; intl_timezone_locale; intl_format_number; intl_format_number_patterns; intl_format_getters; intl_format_numbering; intl_format_date; intl_format_parse; intl_format_date_parse; intl_format_date_parse_lenient; intl_format_date_relative; intl_format_date_relative_parse; intl_format_date_setters; intl_format_date_julian; intl_format_date_proleptic; intl_format_date_roc; intl_format_time_zone; intl_format_message; dom; dom_modern; dom_html; dom_html_bytes; dom_html_depth; dom_html_encodings; dom_charsets; dom_schema; dom_token; dom_extension; dom_all_extension; dom_include; dom_namechar; dom_integer; dom_length; dom_boolean; dom_nested_choice; curl; value_stream_lines; value_stream_select; value_throwing_closures; value_text_functions; http_stream ;;
    *) echo "usage: scripts/record.sh value|value-array-access|value-decode|value-json|value-json-recursion|value-dates|value-named-zones|value-streams|value-stream-contexts|value-stream-wrappers|value-stream-files|value-format-hour|value-exception-codes|value-exception-chain|value-iteration|value-mt-rand|value-hash-context|value-spl|value-sprintf-g|value-args|value-functions|value-enums|value-lazy-properties|value-date-interval|value-var-dump|value-serialize-refs|value-unserialize-options|value-base64-strict|value-htmlspecialchars-once|value-reflection|value-deep-clone|hash|date|date-list-identifiers|date-zones|date-zone-after|date-year-after-time|date-signed-year|date-texts|date-from-format|date-gap|date-relative|date-period|date-diff-objects|date-methods|date-ranges|intl|intl-idn|intl-timezone-locale|intl-format-number|intl-format-number-patterns|intl-format-getters|intl-format-numbering|intl-format-date|intl-format-parse|intl-format-date-parse|intl-format-date-parse-lenient|intl-format-date-relative|intl-format-date-relative-parse|intl-format-date-setters|intl-format-date-julian|intl-format-date-proleptic|intl-format-date-roc|intl-format-time-zone|intl-format-message|dom|dom-modern|dom-html|dom-html-bytes|dom-html-depth|dom-html-encodings|dom-charsets|dom-schema|dom-token|dom-extension|dom-all-extension|dom-include|dom-namechar|dom-integer|dom-length|dom-boolean|dom-nested-choice|curl|value-stream-lines|value-stream-select|value-throwing-closures|value-text-functions|http-stream|all" >&2; exit 2 ;;
esac
