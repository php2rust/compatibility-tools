<?php

// Records PHP's http:// and https:// stream wrapper for the module http_stream:
// fopen($url, 'r', false, $context) and the stream functions on what it
// returns. Each case of php_http_stream_cases.json has its own server, a
// child process that follows the case's steps on each connection. A case
// gives the context, the calls made on the open stream and the steps of the
// server; the recording adds the requests the server got, what fopen() and
// each call answered, and every warning and notification in the order they
// came. The callback throws at the `throw_nth` notification with the code
// `throw_at`, the error handler at a message with `throw_at_error`. A case with
// `enable_crypto` uses stream_socket_enable_crypto() on an
// open socket in place of fopen(), without notifications. {port} and {dir}
// stand for the server's port and the directory of the certificates, which are
// made anew for each recording.
//
// Run by `scripts/record.sh http-stream`.

const PORT = 8058;

$cases = json_decode(file_get_contents(__DIR__.'/php_http_stream_cases.json'), true, 64, \JSON_THROW_ON_ERROR);
$dir = sys_get_temp_dir().'/http-stream';
mkdir($dir);

/** Makes a key and a certificate, signed by $issuer or by itself; $cn '' for a subject without a common name. */
function certificate(string $name, string $cn, string $extensions, ?array $issuer = null, int $days = 3650): array
{
    global $dir;
    file_put_contents("$dir/$name.cnf", "[req]\ndistinguished_name=dn\n[dn]\n[ext]\n$extensions\n");
    $config = ['config' => "$dir/$name.cnf", 'x509_extensions' => 'ext', 'digest_alg' => 'sha256', 'private_key_bits' => 2048];
    $key = openssl_pkey_new($config);
    $csr = openssl_csr_new('' === $cn ? ['organizationName' => 'Test'] : ['commonName' => $cn], $key, $config);
    $x509 = openssl_csr_sign($csr, $issuer[0] ?? null, $issuer[1] ?? $key, $days, $config, random_int(1, 1 << 30));
    openssl_x509_export($x509, $pem);
    openssl_pkey_export($key, $keyPem, null, $config);
    file_put_contents("$dir/$name.crt", $pem);
    file_put_contents("$dir/$name.key", $keyPem);
    file_put_contents("$dir/$name.pem", $pem.$keyPem);

    return [$x509, $key, $config];
}

$ca = certificate('ca', 'Test CA', "basicConstraints=critical,CA:TRUE\nkeyUsage=keyCertSign,cRLSign");
certificate('other-ca', 'Other CA', 'basicConstraints=critical,CA:TRUE');
certificate('server', 'localhost', "subjectAltName=DNS:localhost,DNS:*.wild.test,IP:127.0.0.1", $ca);
certificate('cn-only', 'cn.test', 'basicConstraints=CA:FALSE', $ca);
certificate('wildcard-cn', '*.cn.test', 'basicConstraints=CA:FALSE', $ca);
certificate('self-signed', 'localhost', 'subjectAltName=DNS:localhost');
certificate('expired', 'localhost', 'subjectAltName=DNS:localhost', $ca, 0);
certificate('wildcards', 'localhost', 'subjectAltName=DNS:f*.part.test,DNS:a.*.mid.test,DNS:*.top,DNS:*b.two.test,IP:::1', $ca);
certificate('no-cn', '', 'basicConstraints=CA:FALSE', $ca);
certificate('email-san', 'localhost', 'subjectAltName=email:a@b.test', $ca);
$intermediate = certificate('intermediate', 'Test Intermediate', "basicConstraints=critical,CA:TRUE\nkeyUsage=keyCertSign", $ca);
certificate('leaf', 'localhost', 'subjectAltName=DNS:localhost', $intermediate);
file_put_contents("$dir/chain.pem", file_get_contents("$dir/leaf.pem").file_get_contents("$dir/intermediate.crt"));
[, $clientKey, $config] = certificate('client', 'client.test', 'basicConstraints=CA:FALSE', $ca);
openssl_pkey_export($clientKey, $encrypted, 'secret', $config + ['encrypt_key' => true]);
file_put_contents("$dir/client-encrypted.key", $encrypted);
file_put_contents("$dir/client-encrypted.pem", file_get_contents("$dir/client.crt").$encrypted);
file_put_contents("$dir/garbage.pem", "garbage\n");
// A certificate of X.509 version 1, without extensions, which
// `openssl x509 -req` makes and rcgen cannot: kept in the crate's tests/data
// with its authority, and the key of the server there.
$data = __DIR__.'/../../crates/php2rs-compatibility-tools/tests/http_stream/data';
copy("$data/v1-ca.crt", "$dir/v1-ca.crt");
file_put_contents("$dir/v1.pem", file_get_contents("$data/v1.crt").file_get_contents("$data/server.key"));
mkdir("$dir/capath");
copy("$dir/ca.crt", "$dir/capath/".openssl_x509_parse(file_get_contents("$dir/ca.crt"))['hash'].'.0');
mkdir("$dir/empty");
$fingerprints = [];
foreach (['md5', 'sha1', 'sha256'] as $algorithm) {
    $fingerprint = openssl_x509_fingerprint(file_get_contents("$dir/server.crt"), $algorithm);
    $fingerprints += ['{'.$algorithm.'}' => $fingerprint, '{'.strtoupper($algorithm).'}' => strtoupper($fingerprint)];
}

$serverCode = <<<'PHP'
$in = json_decode(stream_get_contents(STDIN), true);
$ssl = ($in['server_ssl'] ?? []) + ['local_cert' => $in['dir'].'/server.pem'];
array_walk($ssl, static function (&$v) use ($in) { $v = is_string($v) ? str_replace('{dir}', $in['dir'], $v) : $v; });
$server = stream_socket_server('tcp://127.0.0.1:'.$in['port'], $e, $m, \STREAM_SERVER_BIND | \STREAM_SERVER_LISTEN, stream_context_create(['ssl' => $ssl, 'socket' => ['so_reuseaddr' => true]]));
echo "ready\n";
$n = 0;
foreach ($in['connections'] as $steps) {
    $tls = true;
    $c = stream_socket_accept($server, 10);
    if (!$c) { exit; }
    foreach ($steps as [$step, $argument]) {
        switch ($step) {
            case 'request':
                $request = '';
                while (!str_contains($request, "\r\n\r\n") && false !== $l = fgets($c)) { $request .= $l; }
                if (preg_match('/^content-length: *(\d+)/mi', $request, $m)) {
                    while (strlen($request) < strpos($request, "\r\n\r\n") + 4 + $m[1] && '' !== $l = (string) fread($c, 8192)) { $request .= $l; }
                }
                // What follows the length or a blank line.
                stream_set_blocking($c, false);
                usleep(10000);
                $request .= fread($c, 8192);
                stream_set_blocking($c, true);
                // Not the bytes of a handshake that failed.
                file_put_contents($in['dir'].'/request-'.$n++, $tls ? $request : '');
                break;
            case 'send': @fwrite($c, $argument); break;
            case 'send64': @fwrite($c, base64_decode($argument)); break;
            case 'pause': usleep($argument * 1000); break;
            case 'tls':
                $tls = @stream_socket_enable_crypto($c, true, $argument ?? \STREAM_CRYPTO_METHOD_TLS_SERVER);
                break;
            case 'client':
                $peer = stream_context_get_options($c)['ssl']['peer_certificate'] ?? null;
                file_put_contents($in['dir'].'/client-cn', $peer ? openssl_x509_parse($peer)['subject']['CN'] : 'none');
                break;
            case 'crypto':
                $crypto = stream_get_meta_data($c)['crypto'] ?? [];
                file_put_contents($in['dir'].'/crypto', json_encode(array_diff_key($crypto, ['cipher_version' => 1])));
                break;
            case 'die': posix_kill(getmypid(), 9); break;
        }
    }
    // Not at once, so that what the client reads before the end is the same
    // each time.
    usleep(40000);
    fclose($c);
}
PHP;

function fill(mixed $value): mixed
{
    global $dir, $fingerprints;

    return match (true) {
        is_string($value) => strtr($value, ['{port}' => (string) PORT, '{dir}' => $dir] + $fingerprints),
        is_array($value) => array_map(fill(...), $value),
        default => $value,
    };
}

/** Text as a string when it is UTF-8, else as {"base64": ...}. */
function out(mixed $value): mixed
{
    global $dir;
    if (is_string($value)) {
        $value = strtr($value, [$dir => '{dir}', ':'.PORT => ':{port}']);

        return preg_match('//u', $value) ? $value : ['base64' => base64_encode($value)];
    }

    return is_array($value) ? array_map(out(...), $value) : $value;
}

$recorded = [];
foreach ($cases as $case) {
    array_map(unlink(...), array_merge(glob("$dir/request-*"), glob("$dir/client-cn"), glob("$dir/crypto")));
    $process = null;
    if ($case['connections'] ?? null) {
        $process = proc_open([\PHP_BINARY, '-r', $serverCode], [['pipe', 'r'], ['pipe', 'w'], ['file', '/dev/null', 'w']], $pipes);
        fwrite($pipes[0], json_encode(['port' => PORT, 'dir' => $dir, 'connections' => fill($case['connections']), 'server_ssl' => $case['server_ssl'] ?? []]));
        fclose($pipes[0]);
        fgets($pipes[1]);
    }
    $events = $count = [];
    $parameters = ['notification' => static function (int $code, int $severity, ?string $message, int $messageCode, int $transferred, int $max) use (&$events, &$count, $case) {
        $events[] = ['notification', $code, $severity, out($message), $messageCode, $transferred, $max];
        $count[$code] = ($count[$code] ?? 0) + 1;
        if (($case['throw_at'] ?? null) === $code && $count[$code] === ($case['throw_nth'] ?? 1)) {
            throw new RuntimeException('thrown by the callback', 7);
        }
    }];
    $context = stream_context_create(fill($case['options'] ?? []), ($case['enable_crypto'] ?? false) ? [] : $parameters);
    set_error_handler(static function (int $type, string $message) use (&$events, $case) {
        $events[] = ['error', $type, out($message)];
        if (isset($case['throw_at_error']) && str_contains($message, $case['throw_at_error'])) {
            throw new RuntimeException('thrown by the handler', 8);
        }

        return true;
    });
    foreach ($case['ini'] ?? [] as $name => $value) {
        ini_set($name, $value);
    }
    $started = microtime(true);
    $h = null;
    try {
        if ($case['enable_crypto'] ?? false) {
            // TLS on an open socket, after a line from the server
            $h = stream_socket_client('tcp://127.0.0.1:'.PORT, $code, $message, 5, \STREAM_CLIENT_CONNECT, $context);
            $events[] = ['line', out(fgets($h))];
            $events[] = ['enable_crypto', stream_socket_enable_crypto($h, true, \STREAM_CRYPTO_METHOD_ANY_CLIENT)];
            $h = end($events)[1] ? $h : null;
        } else {
            $h = fopen(fill($case['url'] ?? 'http://127.0.0.1:{port}/'), $case['mode'] ?? 'r', false, $context);
            $events[] = ['fopen', (bool) $h];
        }
    } catch (Throwable $e) {
        $events[] = ['thrown', $e::class, out($e->getMessage()), $e->getCode()];
    }
    if ($h) {
        $calls = $case['calls'] ?? [['meta'], ['contents'], ['meta']];
        foreach ($calls as $call) {
            $a = array_slice($call, 1);
            try {
                $result = match ($call[0]) {
                    'meta' => stream_get_meta_data($h),
                    'context' => stream_context_get_options($h),
                    'fread' => fread($h, ...$a),
                    'line' => stream_get_line($h, ...$a),
                    'contents' => stream_get_contents($h, ...$a),
                    'timeout' => stream_set_timeout($h, ...$a),
                    'blocking' => stream_set_blocking($h, ...$a),
                    'eof' => feof($h),
                    'tell' => ftell($h),
                    'write' => fwrite($h, ...$a),
                    'seek' => fseek($h, ...$a),
                    'rewind' => rewind($h),
                    'flush' => fflush($h),
                    'stat' => fstat($h),
                    'close' => fclose($h),
                    'sleep' => usleep($a[0] * 1000),
                    'select' => (static function () use ($h, $a) {
                        $r = [$h];
                        $w = $e = null;

                        return stream_select($r, $w, $e, 0, $a[0] * 1000);
                    })(),
                    'is_resource' => is_resource($h),
                    'type' => get_resource_type($h),
                    'certificates' => (static function () use ($context) {
                        $ssl = stream_context_get_options($context)['ssl'] ?? [];
                        $cn = static fn ($c) => openssl_x509_parse($c)['subject']['CN'];

                        return [isset($ssl['peer_certificate']) ? $cn($ssl['peer_certificate']) : null, isset($ssl['peer_certificate_chain']) ? array_map($cn, $ssl['peer_certificate_chain']) : null];
                    })(),
                };
            } catch (Throwable $e) {
                $events[] = ['thrown', $e::class, out($e->getMessage()), $e->getCode()];
                continue;
            }
            $events[] = [$call[0], out($result)];
        }
    }
    $elapsed = microtime(true) - $started;
    $h = null;
    restore_error_handler();
    foreach ($case['ini'] ?? [] as $name => $_) {
        ini_restore($name);
    }
    if ($process) {
        usleep(30000);
        proc_terminate($process);
        proc_close($process);
    }
    $requests = [];
    for ($i = 0; is_file("$dir/request-$i"); ++$i) {
        $requests[] = out(file_get_contents("$dir/request-$i"));
    }
    $recorded[] = $case + array_filter([
        'client' => is_file("$dir/client-cn") ? file_get_contents("$dir/client-cn") : null,
        'crypto' => is_file("$dir/crypto") ? json_decode(file_get_contents("$dir/crypto")) : null,
    ], static fn ($v) => null !== $v) + [
        'requests' => $requests,
        'events' => $events,
        'tenths' => (int) round($elapsed * 10),
    ];
}

// A line for each case.
$json = static fn (mixed $value): string => json_encode($value, \JSON_THROW_ON_ERROR | \JSON_UNESCAPED_SLASHES | \JSON_UNESCAPED_UNICODE | \JSON_PRESERVE_ZERO_FRACTION);
echo '{"php":', $json(\PHP_VERSION), ',"openssl":', $json(\OPENSSL_VERSION_TEXT), ",\"cases\":[\n", implode(",\n", array_map($json, $recorded)), "\n]}\n";
