<?php
// filter_var() with FILTER_VALIDATE_EMAIL and FILTER_VALIDATE_URL, for
// crates/php2rs-compatibility-tools/tests/value/data/filter_address.json
// (scripts/record.sh value-filter-address). "answered" holds the inputs
// the Rust port answers, "refused" those it refuses (PHP's answer is
// recorded for them too). Each case is [value, filter, options, result].

$l63 = str_repeat('a', 63);
$atext = ['a', 'user', 'first.last', 'a.b.c', 'x+tag', "o'neil", 'a!b', '#hash', '~t', 'x_y-z', 'UPPER', '09', 'a{b}', 'a|b', 'a=b', 'a?b', 'a^b', 'a`b', 'a$b', 'a%b', 'a&b', 'a*b', 'a/b', str_repeat('long', 16)];
$domains = ['example.com', 'ex-ample.co.uk', 'a.io', 'sub.domain.org', 'x1.y2.zz', 'EXAMPLE.COM', 'a.b.c.d.e.travel', $l63.'.com', 'e.xn--p1ai', 'example.c1', 'example.c', '123.com', 'ex--ample.com'];

$emails = [];
foreach ($atext as $local) {
    foreach (['example.com', 'ex-ample.co.uk', 'a.io'] as $domain) {
        $emails[] = $local.'@'.$domain;
    }
}
foreach ($domains as $domain) {
    $emails[] = 'user@'.$domain;
}
foreach ([250, 253, 254, 255, 256, 320] as $total) {
    $labels = [];
    for ($rest = $total - 65; $rest > 0; $rest -= $take + 1) {
        $take = min(63, $rest > 65 ? $rest - 2 : $rest);
        $labels[] = str_repeat('d', $take);
    }
    $emails[] = str_repeat('l', 64).'@'.implode('.', $labels);
}
foreach ([60, 61, 62, 63] as $n) {
    $emails[] = 'x@'.implode('.', [$l63, $l63, $l63]).'.'.str_repeat('b', $n);
}
array_push($emails, '', 'plain', '@example.com', 'user@', 'user@@example.com', 'a@b@example.com', 'a..b@example.com', '.a@example.com', 'a.@example.com', 'user@localhost',
    'user@-ex.com', 'user@ex-.com', 'user@ex..com', 'user@example.123', 'a b@example.com', 'user@ex_ample.com', str_repeat('l', 65).'@example.com',
    'user@'.str_repeat('a', 64).'.com', 'user@example.com.', ' user@example.com', 'user@example.com ', "\u{fc}ser@example.com", "user@ex\u{e4}mple.com",
    'a,b@example.com', 'a:b@example.com', 'a;b@example.com', 'a<b@example.com', 'a>b@example.com', 'a]b@example.com');
$refusedEmails = ['"quoted"@example.com', 'a"b@example.com', 'a\\b@example.com', 'a(b@example.com', 'a)b@example.com', '(c)a@example.com', 'a[b@example.com', 'user@[127.0.0.1]', "a\tb@example.com", "user@example.com\n", "a\x7fb@example.com"];

$hosts = ['example.com', 'a.b.c', 'localhost', 'EXAMPLE.org', 'x-y.z9', '127.0.0.1', $l63.'.com', 'a', '1', 'xn--p1ai', 'ex--ample.com', '0.0.0.0', '999.999.999.999', 'example.com.', implode('.', [$l63, $l63, $l63, str_repeat('a', 61)])];
$paths = ['', '/', '/foo', '/foo/bar.html', '/a-b_c~d.e', '/%20x', '/a:b@c', "/!$&'()*+,;=", '/foo/', '/a<b', '/a"b', '/a{b}', '/a|b', '/a\\b', '/a^b', '/a`b', '/a[b]', '/%zz', '/%2', '/%'];
$queries = ['', '?', '?a=1', '?a=1&b=2', '?q=%41', '?a/b?c', '?a<b>', '?='];
$fragments = ['', '#', '#top', '#a/b?c', '#a<b'];
$urls = [];
foreach (['http', 'https', 'HTTP', 'HTTPS'] as $scheme) {
    foreach ($hosts as $host) {
        foreach (['/foo', ''] as $path) {
            $urls[] = $scheme.'://'.$host.$path;
        }
    }
}
foreach ($paths as $path) {
    foreach ($queries as $query) {
        $urls[] = 'http://example.com'.$path.$query;
    }
}
foreach ($fragments as $fragment) {
    foreach (['', '/x', '?a=1', '/x?'] as $before) {
        $urls[] = 'http://example.com'.$before.$fragment;
    }
}
foreach ([':80', ':8080', ':65535', ':0', ':65536', ':99999', ':123456', ':', ':abc'] as $port) {
    $urls[] = 'http://example.com'.$port.'/x';
    $urls[] = 'http://a.b.c'.$port;
}
array_push($urls, '', 'example.com', '//example.com/x', 'http://', 'http:///x', 'http://?a', 'http://#x', 'http://ex ample.com/', 'http://ex_ample.com/', 'http://-ex.com/',
    'http://ex-.com/', 'http://example..com/', 'http://.example.com/', 'http://'.str_repeat('a', 64).'.com/', 'http://example.com/a b', 'http://example.com/?a b',
    'http://example.com/#a b', "http://example.com/\u{e4}", "http://example.com/?\u{e4}");
$refusedUrls = ['http:/example.com', 'http:example.com', 'https:/x', 'mailto:a@b.c', 'ftp://example.com/x', 'file:///etc/passwd', 'foo://bar', 'javascript:alert(1)', 'x:y',
    'http://user:pw@example.com/', 'http://user@example.com/', 'http://[::1]/', "http://ex\u{e4}mple.com/", "http://example.com/a\tb", "http://example.com/\x7f", 'http://example.com/#a#b', 'http://example.com:8a/x', 'http://a.b.c:8a',
    'http://'.implode('.', [$l63, $l63, $l63, $l63]).'/'];

$urlOptions = [0, FILTER_FLAG_PATH_REQUIRED, FILTER_FLAG_QUERY_REQUIRED, FILTER_FLAG_PATH_REQUIRED | FILTER_FLAG_QUERY_REQUIRED, ['flags' => FILTER_FLAG_PATH_REQUIRED]];
$shapeOptions = [FILTER_NULL_ON_FAILURE, ['options' => ['default' => 'D']], FILTER_FORCE_ARRAY];

function record(array $values, int $filter, array $optionSets): array
{
    $cases = [];
    foreach ($optionSets as $options) {
        foreach ($values as $value) {
            $cases[] = [$value, $filter, $options, filter_var($value, $filter, $options)];
        }
    }

    return $cases;
}

$answered = array_merge(
    record($emails, FILTER_VALIDATE_EMAIL, [0]),
    record(['user@example.com', 'plain'], FILTER_VALIDATE_EMAIL, $shapeOptions),
    record([['a' => 'user@example.com', 'b' => 'plain']], FILTER_VALIDATE_EMAIL, [FILTER_REQUIRE_ARRAY]),
    record($urls, FILTER_VALIDATE_URL, $urlOptions),
    record(['http://example.com/foo', 'example.com'], FILTER_VALIDATE_URL, $shapeOptions),
);
$refused = array_merge(
    record($refusedEmails, FILTER_VALIDATE_EMAIL, [0]),
    record(['user@example.com'], FILTER_VALIDATE_EMAIL, [FILTER_FLAG_EMAIL_UNICODE]),
    record($refusedUrls, FILTER_VALIDATE_URL, [0]),
    record(['http://example.com/foo'], FILTER_VALIDATE_URL, [FILTER_FLAG_HOSTNAME]),
);

echo json_encode(['answered' => $answered, 'refused' => $refused], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
