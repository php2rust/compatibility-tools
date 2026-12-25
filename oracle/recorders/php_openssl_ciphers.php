<?php

// Records which cipher suites PHP offers for the ssl context option
// `ciphers`, for the module http_stream: the suites of TLS 1.2 in its
// ClientHello, in their order. `suites` has those that rustls knows too, by
// OpenSSL's names, `others` counts the rest (without the two signals
// TLS_EMPTY_RENEGOTIATION_INFO_SCSV and TLS_FALLBACK_SCSV). Where PHP sends
// no ClientHello both are null and `errors` has its warnings. `names` are the
// suites that the command openssl knows.
//
// Run by `scripts/record.sh http-stream`.

const SUITES = [
    0xC02F => 'ECDHE-RSA-AES128-GCM-SHA256',
    0xC02B => 'ECDHE-ECDSA-AES128-GCM-SHA256',
    0xC030 => 'ECDHE-RSA-AES256-GCM-SHA384',
    0xC02C => 'ECDHE-ECDSA-AES256-GCM-SHA384',
    0xCCA9 => 'ECDHE-ECDSA-CHACHA20-POLY1305',
    0xCCA8 => 'ECDHE-RSA-CHACHA20-POLY1305',
];

/** The cipher suites of a ClientHello. */
function suites(string $hello): array
{
    // Record header, message header, version and random, session id
    $at = 5 + 4 + 2 + 32;
    $at += 1 + ord($hello[$at]);
    $length = unpack('n', $hello, $at)[1];

    return array_values(array_diff(unpack('n*', substr($hello, $at + 2, $length)), [0x00FF, 0x5600]));
}

$listener = stream_socket_server('tcp://127.0.0.1:0');
$recorded = [];
$words = json_decode(file_get_contents(__DIR__.'/php_openssl_ciphers.json'), true, 8, \JSON_THROW_ON_ERROR);
foreach ($words as $list) {
    $client = stream_socket_client('tcp://'.stream_socket_get_name($listener, false));
    $server = stream_socket_accept($listener);
    stream_set_blocking($client, false);
    stream_set_timeout($server, 0, 20000);
    $ssl = ['max_proto_version' => \STREAM_CRYPTO_PROTO_TLSv1_2] + (null === $list ? [] : ['ciphers' => $list]);
    stream_context_set_options($client, ['ssl' => $ssl]);
    $errors = [];
    set_error_handler(static function (int $type, string $message) use (&$errors) {
        $errors[] = $message;

        return true;
    });
    stream_socket_enable_crypto($client, true, \STREAM_CRYPTO_METHOD_TLS_CLIENT);
    restore_error_handler();
    $hello = (string) fread($server, 65536);
    // An alert when no suite is left
    $offered = str_starts_with($hello, "\x16") ? suites($hello) : null;
    $known = null === $offered ? null : array_values(array_intersect_key(array_replace(array_flip($offered), array_intersect_key(SUITES, array_flip($offered))), SUITES));
    $recorded[] = ['ciphers' => $list, 'suites' => $known, 'others' => null === $offered ? null : count($offered) - count($known)] + ($errors ? ['errors' => $errors] : []);
}

$json = static fn (mixed $value): string => json_encode($value, \JSON_THROW_ON_ERROR | \JSON_UNESCAPED_SLASHES);
// Every suite that OpenSSL has a name for, without those of TLS 1.3
$names = explode(':', trim(shell_exec("openssl ciphers 'ALL:COMPLEMENTOFALL:@SECLEVEL=0'")));
$names = array_values(array_filter($names, static fn (string $name): bool => !str_starts_with($name, 'TLS_')));
echo '{"php":', $json(\PHP_VERSION), ',"openssl":', $json(\OPENSSL_VERSION_TEXT), ',"names":', $json($names), ",\"cases\":[\n", implode(",\n", array_map($json, $recorded)), "\n]}\n";
