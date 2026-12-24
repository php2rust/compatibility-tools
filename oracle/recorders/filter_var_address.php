<?php
// filter_var() with FILTER_VALIDATE_EMAIL, FILTER_VALIDATE_URL and
// FILTER_VALIDATE_IP, for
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
$otherEmails = ['"quoted"@example.com', 'a"b@example.com', 'a\\b@example.com', 'a(b@example.com', 'a)b@example.com', '(c)a@example.com', 'a[b@example.com', 'user@[127.0.0.1]', "a\tb@example.com", "user@example.com\n", "a\x7fb@example.com"];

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
$otherUrls = ['http:/example.com', 'http:example.com', 'https:/x', 'mailto:a@b.c', 'ftp://example.com/x', 'file:///etc/passwd', 'foo://bar', 'javascript:alert(1)', 'x:y',
    'http://user:pw@example.com/', 'http://user@example.com/', 'http://[::1]/', "http://ex\u{e4}mple.com/", "http://example.com/a\tb", "http://example.com/\x7f", 'http://example.com/#a#b', 'http://example.com:8a/x', 'http://a.b.c:8a',
    'http://'.implode('.', [$l63, $l63, $l63, $l63]).'/'];

// Quoted local parts, comments and address literals.
array_push($otherEmails, '""@c.de', '"ab"@c.de', '"a@b"@c.de', '"a"b@c.de', 'a"b"@c.de', '"a".b@c.de', 'b."a"@c.de', '"a"."b"@c.de', '"a".@c.de', '."a"@c.de',
    '"a@c.de', '"a\"@c.de', '"a\\\\"@c.de', '"a"@c', 'a@(c)b.de', 'a@"b".de', 'a@b\.de');
for ($i = 0; $i < 128; ++$i) {
    $c = \chr($i);
    array_push($otherEmails, '"'.$c.'"@c.de', '"a'.$c.'b"@c.de', '"\\'.$c.'"@c.de', 'a'.$c.'b@c.de', 'a@b'.$c.'c.de');
}
array_push($otherEmails, "\"\u{e9}\"@c.de", "\"\\\u{e9}\"@c.de");
foreach (range(60, 68) as $n) {
    array_push($otherEmails, str_repeat('a', $n).'@c.de', '"'.str_repeat('a', $n).'"@c.de', '"'.str_repeat('\a', $n).'"@c.de', '"a".'.str_repeat('a', $n).'@c.de', str_repeat('a.', 30).str_repeat('a', $n - 59).'@c.de');
}
$ips = ['0.0.0.0', '255.255.255.255', '1.2.3.4', '01.2.3.4', '1.2.3.04', '1.2.3.00', '1.2.3.256', '1.2.3', '1.2.3.4.5', '1.2.3.', '.1.2.3', '1..2.3', ' 1.2.3.4', '1.2.3.4 ', "1.2.3.4\n", '1.2.3.4/8', '+1.2.3.4', '0x1.2.3.4', '1.2.3.1000', '',
    '::', '::1', '1::', '1::8', '1:2:3:4:5:6:7:8', '1:2:3:4:5:6:7', '1:2:3:4:5:6:7:8:9', '1:2:3:4:5:6:7::', '::2:3:4:5:6:7:8', '::1:2:3:4:5:6:7:8', '1:2:3:4::5:6:7:8', '1:2:3::5:6:7:8', '1:::2', '1::2::3', ':1:2:3:4:5:6:7', '1:2:3:4:5:6:7:', ':',
    '::ffff:1.2.3.4', '::1.2.3.4', '::FFFF:1.2.3.4', '1:2:3:4:5:6:1.2.3.4', '1:2:3:4:5:6:7:1.2.3.4', '1:2:3:4:5:1.2.3.4', '1::1.2.3.4', '::1.2.3.256', '::01.2.3.4', '::1.2.3', '1.2.3.4::', '::1.2.3.4:5', 'FE80::a', 'fe80::1%eth0', '[::1]', '::12345', '::0001', '::00001', '::g', '1:2', 'a', 'abcd', '::1 ', ' ::1', '2001:db8::/32', '0:0:0:0:0:0:0:0',
    '1:2:3:4:5:6:7::8', '1:2:3:4:5:6::8', '1:2:3:4:5:6::1.2.3.4', '1:2:3:4:5::1.2.3.4', '1:2:3:4::1.2.3.4', '::2:3:4:5:6:1.2.3.4', '::3:4:5:6:1.2.3.4', '::1:2:3:4:5:6:7'];
foreach ($ips as $ip) {
    array_push($otherEmails, "foo@[$ip]", "foo@[IPv6:$ip]");
    array_push($otherUrls, "http://$ip/", "http://[$ip]/", "ftp://[$ip]");
}
array_push($otherEmails, 'foo@[ipv6:::1]', 'foo@[IPV6:::1]', 'foo@[IPv4:1.2.3.4]', 'foo@[]', 'foo@[x]', 'foo@[1.2.3.4', 'foo@1.2.3.4]', 'foo@1.2.3.4');

// Other schemes, user info, IP literals, ports and each byte in each part.
array_push($otherUrls, 'mailto:', 'mailto:x', 'MAILTO:x', 'mailto:a b', 'mailto://x', 'mailto://', 'mailto:/', 'mailto:/x', 'mailto:?q', 'mailto:#f', 'mailto:80', 'mailto:123456', 'mailto:1/a', "mailto:\u{fc}", "mailto:a\nb",
    'news:x', 'news:', 'news://', 'news:///', 'news://a/b', 'news:?q', 'NEWS:x', 'file:x', 'file:', 'file://', 'file:///', 'file:/x', 'file:////a', 'file:?x', 'FILE:///x', 'file://a/b', 'file://h',
    'ftp://ex_ample.com/', 'ftp://-a', 'ftp://a b/', 'ftp://./', 'ftp://a:/', 'ftp://a:80', 'ftp://a:', 'ftp://a:b/', 'ftp://a:99999/', 'ftp://[zz]/', 'ftp://[zz/', 'ftp://x]/', "ftp://\u{fc}.de",
    'foo://b_r', 'foo://', 'foo:///x', 'foo:bar', 'foo:/bar', 'foo:?q', 'foo:#f', 'foo:12', 'foo:12/x', 'foo:80', 'foo:123456', 'foo://?q', 'foo://a?q', 'foo://#f', 'foo://%41/', 'foo://a..b/', 'foo://.a', "foo://a\tb",
    'a:b@c', 'javascript://a', 'tel:123', 'tel:+1', 'data:text/plain,x', 'urn:a:b', 'ssh://git@host/x', 'ssh://u:p@h:22/x', 'ssh://a:22', '1a://b', 'a+b://c', 'a.b-c://d', 'a_b://c', "\u{e4}://b", '://b', ':b', ':', 'svn+ssh://a/b',
    'http://[::1]:80/', 'http://[::1', 'http://[zz]/', 'http://[::1]x/', 'http://[::1]:x/', 'http://x[::1]/', 'http://[::1%25eth0]/', 'http://u@h/', 'http://u:p@h/', 'http://@h/', 'http://:@h/', 'http://:p@h/', 'http://u:@h/', 'http://u p@h/', 'http://u%20p@h/', 'http://u:p%2@h/', "http://\u{fc}@h/",
    'http://a@b@c/', 'http://a%zz@c/', 'http://a%4g@c/', 'http://%@c/', 'http://a:b:c@d/', 'http:////a', 'http://./', 'http://a../', 'http://a.b./', 'http://a?b', 'http://a#', 'http://a:80?b', '//a/b',
    'http://a:80a/', 'http://a:a8/', 'http://a:+8/', 'http://a:-8/', 'http://a: 8/', 'http://a:00080/', 'http://a:000080/', 'http://a:80:90/', 'foo://a:8a/', 'http://a/#b#c', 'http://1.2.3.4.5/', 'http://256.1.1.1/');
for ($i = 0; $i < 128; ++$i) {
    $c = \chr($i);
    array_push($otherUrls, "http://a{$c}b@h/", "http://a:a{$c}b@h/", "ftp://a{$c}b@h/", "http://a{$c}b/", "foo://a{$c}b/", "foo://a/a{$c}b", "foo://a/?{$c}b", "foo://a/#{$c}b", "mailto:a{$c}b", "a{$c}b://h");
}
foreach ([252, 253, 254, 255, 300] as $n) {
    $host = substr(str_repeat($l63.'.', 5), 0, $n);
    array_push($otherUrls, "http://$host/", "http://$host./", "foo://$host/");
}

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
    record($otherEmails, FILTER_VALIDATE_EMAIL, [0]),
    record($otherUrls, FILTER_VALIDATE_URL, array_slice($urlOptions, 0, 3)),
    record($ips, FILTER_VALIDATE_IP, [0, FILTER_FLAG_IPV4, FILTER_FLAG_IPV6, FILTER_FLAG_IPV4 | FILTER_FLAG_IPV6]),
    record(['1.2.3.4', 'x', null, ['1.2.3.4']], FILTER_VALIDATE_IP, $shapeOptions),
);
$refused = array_merge(
    record(['user@example.com'], FILTER_VALIDATE_EMAIL, [FILTER_FLAG_EMAIL_UNICODE]),
    record(['http://example.com/foo'], FILTER_VALIDATE_URL, [FILTER_FLAG_HOSTNAME]),
    record(['1.2.3.4'], FILTER_VALIDATE_IP, [FILTER_FLAG_NO_PRIV_RANGE, FILTER_FLAG_NO_RES_RANGE, FILTER_FLAG_GLOBAL_RANGE]),
);

echo json_encode(['answered' => $answered, 'refused' => $refused], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
