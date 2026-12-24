"""Writes oracle/recorders/intl_message_formatter_cases.json: the
[locale, pattern, arguments] cases intl_message_formatter.php records
(scripts/record.sh intl-format-message). Arguments are [key, value] pairs;
see the recorder for the encoding of values."""

import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
cases = []


def case(pattern, args=(), locale="en"):
    cases.append([locale, pattern, [list(a) for a in args]])


def pos(*values):
    return [(i, v) for i, v in enumerate(values)]


# Plain text and apostrophes (ApostropheMode DOUBLE_OPTIONAL).
for text in [
    "", "There is one apple", "I don't know", "I don''t know", "'{'", "'{a}'", "'}'",
    "a '{b}' c", "a '{b} c", "'", "''", "'''", "'a'", "a''b", "'{''}'", "x '#' y", "x # y",
    "'|'", "{0} '{0}' {0}", "it's {0}", "'{0'}", "multi\nline {0}", "tab\t{0}", "é {0} ü",
    "日本語 {0}", "{0}{1}{0}", "\u00a0{0}",
]:
    case(text, pos("A", "B"))

# Arguments: numbered, named, missing, extra, whitespace, odd names.
for pattern in [
    "{0}", "{ 0 }", "{1}", "{0} {1} {2}", "{name}", "{ name }", "{name} and {other}", "{_x}",
    "{a1}", "{1a}", "{01}", "{0x}", "{-1}", "{na me}", "{é}", "{name-with-dash}", "{name.dot}",
    "{2147483647}", "{2147483648}", "{99999999999}", "{0,}", "{0, }", "{ 0 , number }",
    "{0,number,}", "{0,NUMBER}", "{0,Number,Integer}",
]:
    case(pattern, pos("A", "B", "C"))
    case(pattern, [("name", "N"), ("other", "O"), ("_x", "X"), ("a1", "A1"), ("é", "E")])
    case(pattern, [])

# Value types in a plain argument.
values = [
    "s", "", 0, 1, -1, 4560, 1234567, -1234567, 2147483647, 2147483648, 9007199254740993,
    -9223372036854775807, 1.5, 0.1, -0.5, 1e21, 1.23456789, 1e-7, 37.07317073170731,
    {"float": "INF"}, {"float": "-INF"}, {"float": "NAN"}, {"float": "-0.0"}, True, False, None,
    "12", "1.5", "1e3", " 12", "12abc", "abc", {"array": [1]}, {"object": "stdClass"},
    {"date": "2024-02-29T13:45:30+00:00"}, "\u00e9", "\xff",
]
for v in values:
    case("{0}", [(0, v)])
    case("x {name} y", [("name", v)])
    case("{0,number}", [(0, v)])
    case("{0,number,integer}", [(0, v)])
    case("{0,date}", [(0, v)])
    case("{0,select,s{S} 1{one} other{O}}", [(0, v)])
    case("{0,plural,one{# one} other{# other}}", [(0, v)])

# Number styles in several locales.
numbers = [0, 1, -1, 4560, 1234567.891, 0.5, 1.005, 2.5, 3.5, -2.5, 123, 37.07317073170731, 0.125, 1e-5]
for locale in ["en", "fr", "de", "ar", "hi", "ja", "ru", "pt_BR", "de_CH", "en_IN"]:
    for style in ["{0}", "{0,number}", "{0,number,integer}", "{0,number,percent}", "{0,number,currency}",
                  "{0,number,#,##0.00}", "{0,number,0000}", "{0,number,#.#}", "{0,number,'#'0}",
                  "{0,number,::percent}", "{0,number,::currency/EUR}", "{0,number,::.00}",
                  "{0,number,::compact-short}", "{0,number,::sign-always}"]:
        for n in numbers:
            case(style, [(0, n)], locale)

# Intl test messages.
case("{0,number,integer} monkeys on {1,number,integer} trees make {2,number} monkeys per tree", pos(4560, 123, 4560 / 123))
case("Hello {name}", [("name", "Fab")])

# Dates and times.
stamps = [0, 1709214330, -1, 1709214330.75, {"date": "2024-02-29T13:45:30+00:00"}, {"date": "1969-07-20T20:17:40+00:00"}, "1709214330", 1e12]
for locale in ["en", "fr", "de", "ja", "ar"]:
    for style in ["{0,date}", "{0,date,short}", "{0,date,medium}", "{0,date,long}", "{0,date,full}",
                  "{0,time}", "{0,time,short}", "{0,time,medium}", "{0,time,long}", "{0,time,full}",
                  "{0,date,yyyy-MM-dd}", "{0,time,HH:mm}", "{0,date,::yMMMd}", "{0,date,EEEE}", "{0,date,'quoted' y}"]:
        for s in stamps:
            case(style, [(0, s)], locale)

# Plural, selectordinal, select.
plural_counts = [0, 1, 2, 3, 4, 5, 10, 11, 12, 21, 22, 25, 100, 101, 1.5, 0.0, 1.0, 2.5, -1, "1", "2", None]
plural_patterns = [
    "{apples, plural, =0 {There are no apples} one {There is one apple} other {There are # apples}}",
    "{n,plural,one{# item} other{# items}}",
    "{n,plural,offset:1 =0{none} =1{only {who}} one{{who} and # other} other{{who} and # others}}",
    "{n,plural, zero{z} one{o} two{t} few{f} many{m} other{x}}",
    "{n,plural,=1{exactly one} =1.5{one and a half} other{#}}",
    "{n,plural,other{#}}",
    "{n,plural,other{'#' and #}}",
    "{n,plural,other{{n} {n,number,integer} #}}",
    "{n,plural,other{{m,plural,other{# inner} } outer #}}",
    "{n,selectordinal,one{#st} two{#nd} few{#rd} other{#th}}",
    "{n,selectordinal,other{#.}}",
    "{n, plural, offset:2 other{#}}",
    "{n,plural,=0{zero}other{#}}",
]
for locale in ["en", "fr", "ru", "ar", "pl", "cy", "ja", "lt"]:
    for pattern in plural_patterns:
        for count in plural_counts:
            case(pattern, [("n", count), ("apples", count), ("m", 7), ("who", "Ann")], locale)

for g in ["male", "female", "other", "x"]:
    for n in [0, 1, 2, 3, 10]:
        case("""{gender_of_host, select,
  female {{num_guests, plural, offset:1
      =0 {{host} does not give a party.}
      =1 {{host} invites {guest} to her party.}
      =2 {{host} invites {guest} and one other person to her party.}
     other {{host} invites {guest} as one of the # people invited to her party.}}}
  male   {{num_guests, plural, offset:1
      =0 {{host} does not give a party.}
      =1 {{host} invites {guest} to his party.}
      =2 {{host} invites {guest} and one other person to his party.}
     other {{host} invites {guest} as one of the # people invited to his party.}}}
  other {{num_guests, plural, offset:1
      =0 {{host} does not give a party.}
      =1 {{host} invites {guest} to their party.}
      =2 {{host} invites {guest} and one other person to their party.}
     other {{host} invites {guest} as one of the # people invited to their party.}}}}""",
             [("gender_of_host", g), ("num_guests", n), ("host", "Fabien"), ("guest", "Guilherme")])

for sel in ["a", "b", "other", "", "A", 1, None, True, 2.5]:
    for pattern in ["{s,select,a{A} b{B} other{O}}", "{s, select, a {A} other {{s}!}}", "{s,select,other{only}}",
                    "{s,select,a{A}b{B}other{O}}", "{s,select, 1 {one} other {O}}"]:
        case(pattern, [("s", sel)])

# Choice.
for n in [-1, 0, 0.5, 1, 1.5, 2, 10, "x", None]:
    for pattern in ["{0,choice,0#no files|1#one file|1<{0,number,integer} files}",
                    "{0,choice,-1#neg|0#zero|1#one|2#two}", "{0,choice,0#a|1≤b|2<c}", "{0,choice,0#'|'quoted|1#x}",
                    "{0,choice,1#only}"]:
        case(pattern, [(0, n)])

# Syntax errors and the other construction failures.
for pattern in [
    "{", "}", "{foo", "Bonjour {name !", "{0", "{0,", "{0,number", "{0,number,", "{0,number,integer",
    "{0,foo}", "{0,foo,bar}", "{}", "{ }", "{,}", "{0,,}", "{0 1}", "a } b", "{0}}", "{{0}}",
    "{0,plural}", "{0,plural,}", "{0,plural, one{x}}", "{0,plural,one{x} other{y} other{z}}",
    "{0,plural,=0{x}}", "{0,plural,=a{x} other{y}}", "{0,plural,offset:x other{y}}", "{0,plural,offset:1 offset:2 other{y}}",
    "{0,plural,other}", "{0,plural,other{y}", "{0,plural,other y}", "{0,plural,one{x}other{y}", "{0,plural,ONE{x} other{y}}",
    "{0,plural,foo{x} other{y}}", "{0,select}", "{0,select,a{x}}", "{0,select,a{x} other{y} a{z}}", "{0,select,=1{x} other{y}}",
    "{0,selectordinal,one{x}}", "{0,choice}", "{0,choice,}", "{0,choice,a#x}", "{0,choice,1#x|0#y}", "{0,choice,0#x|}",
    "{0,number,#,##0.0.0}", "{0,number,::bogus}", "{0,date,::bogus}", "{0,spellout}", "{0,ordinal}", "{0,duration}",
    "{0,number,{1}}", "{0,number,'{'}", "{0,date,{x}}", "{0,select,a{{1}} other{{}}}",
    "{apples, plural,\n    =0    {There are no apples}\n    =1    {There is one apple...}\n}",
    "{apples, plural,\n    =0    {Il n'y a pas de pommes}\n    =1    {Il y a une pomme}\n    autre {Il y a # pommes !}\n}",
    "{apples, plural,\n    =0    {There are no apples}\n    =1    {There is one apple...}\n    other {There are # apples!}\n}",
    "{0,plural,=1{one} =1{again} other{x}}", "{name,plural,other{#}}", "{9999999999999,number}",
    "a very long pattern text before the error which goes on and on {0,unknown} and after it more text",
    "\xffbad", "{0}\u0000{1}",
]:
    case(pattern, pos(1, 2))
    case(pattern, [("name", 3), ("apples", 3)], "fr")

# Locale names.
for locale in ["", "xx", "en_US_POSIX", "root", "zh_Hant_TW", "sr_Latn", "de@currency=CHF", "invalid locale!!", "en-GB"]:
    case("{0,number} {0,date,short} {1}", pos(1234.5, "x"), locale)

# Plural rules of each language, of the locales whose name has a script, and
# of those whose region can have its own rules: ICU looks the rules up by
# the name, cut from the right.
KEYWORDS = "zero{z}one{o}two{t}few{f}many{m}other{x}"
numbers = [0, 1, 2, 3, 5, 6, 8, 10, 11, 20, 21, 22, 40, 41, 80, 100, 102, 1000, 1000000, 0.1, 1.5, 2.0]
kinds = ["plural", "selectordinal"]
pattern = " ".join(f"{{{i},{kind},{KEYWORDS}}}" for kind in kinds for i in range(len(numbers)))
gmt = ROOT / "crates" / "php2rs-compatibility-tools" / "data" / "intl_format" / "date_gmt.tsv"
shipped = [line.split("\t")[0] for line in gmt.read_text(encoding="utf-8").splitlines()]
scripts = [name for name in shipped if len((name.split("_") + [""])[1]) == 4]
languages = [name for name in shipped if "_" not in name]
languages += ["ak", "bh", "iw", "ji", "mo", "sh", "tl"]
for locale in [*languages, *scripts, "pt_BR", "pt_PT", "pt_AO", "pt_Latn_PT", "pt-Latn-PT", "sr_Latn@numbers=latn", "it_CH", "fr_CA"]:
    case(pattern, pos(*numbers), locale)

out = ROOT / "oracle" / "recorders" / "intl_message_formatter_cases.json"
out.write_text(json.dumps([c for c in cases], ensure_ascii=False, indent=0) + "\n", encoding="utf-8", newline="\n")
print(len(cases), "cases")
