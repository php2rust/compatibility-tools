<?php
// stream_get_line(), fgets(), stream_set_timeout(), stream_set_blocking()
// and stream_select() on the streams of php-value
// (crates/php2rs-compatibility-tools/src/value/stream.rs), for
// crates/php2rs-compatibility-tools/tests/value/data/stream_lines.json (scripts/record.sh
// value-stream-lines). Each case opens a stream, "file" for a file with the
// case's data and "closed" for a closed stream, then calls the functions;
// after each call it records the answer (or what was thrown), ftell(),
// feof() and the warnings.

mt_srand(8427);

$errors = [];
set_error_handler(static function (int $level, string $message) use (&$errors): bool {
    $errors[] = $message;

    return true;
});

$path = tempnam(sys_get_temp_dir(), 'lines');
$kinds = ['php://memory', 'php://temp', 'data', 'file', 'closed'];

function open(string $kind, string $data, string $path): mixed
{
    if ('data' === $kind) {
        return fopen('data:text/plain;base64,'.base64_encode($data), 'r');
    }
    if ('file' === $kind) {
        file_put_contents($path, $data);

        return fopen($path, 'r+');
    }
    $h = fopen('closed' === $kind ? 'php://memory' : $kind, 'r+');
    fwrite($h, $data);
    rewind($h);
    if ('closed' === $kind) {
        fclose($h);
    }

    return $h;
}

$cases = [];
foreach ($kinds as $kind) {
    $cases[] = [$kind, "a\nb", [['line', 10, "\n"], ['timeout', 1, 0], ['timeout', 0, 5], ['timeout', -1, 0], ['blocking', false], ['blocking', true], ['line', -1, "\n"], ['line', 10, "\n"], ['line', 10, "\n"]]];
}
for ($i = 0; $i < 400; ++$i) {
    $data = '';
    for ($n = mt_rand(0, 14); $n > 0; --$n) {
        $data .= ['a', 'b', "\n", '-', '--'][mt_rand(0, 4)];
    }
    if (0 === $i % 20) {
        $data = str_repeat('x', mt_rand(8185, 8200)).$data;
    }
    $calls = [];
    for ($n = mt_rand(1, 6); $n > 0; --$n) {
        $calls[] = match (mt_rand(0, 7)) {
            0 => ['read', mt_rand(1, 4)],
            1 => ['seek', mt_rand(0, 6)],
            2 => ['line', 0, ''],
            default => ['line', [0, 1, 2, 3, 4, 5, 8192, 9000][mt_rand(0, 7)], ["\n", '--', '-', '', 'ab'][mt_rand(0, 4)]],
        };
    }
    $cases[] = [$kinds[$i % 4], $data, $calls];
}
// fgets(), after the cases above so that they keep their random numbers.
foreach ($kinds as $kind) {
    $cases[] = [$kind, "a\nb", [['gets'], ['gets', 0], ['gets', -1], ['gets', 1], ['gets', 2], ['gets'], ['gets']]];
}
for ($i = 0; $i < 200; ++$i) {
    $data = '';
    for ($n = mt_rand(0, 14); $n > 0; --$n) {
        $data .= ['a', 'b', "\n", "\r\n", 'ab'][mt_rand(0, 4)];
    }
    if (0 === $i % 20) {
        $data = str_repeat('x', mt_rand(8185, 8200)).$data;
    }
    $calls = [];
    for ($n = mt_rand(1, 6); $n > 0; --$n) {
        $calls[] = match (mt_rand(0, 6)) {
            0 => ['read', mt_rand(1, 4)],
            1 => ['seek', mt_rand(0, 6)],
            2 => ['line', 3, "\n"],
            3 => ['gets'],
            default => ['gets', [1, 2, 3, 4, 5, 8192, 9000][mt_rand(0, 6)]],
        };
    }
    $cases[] = [$kinds[$i % 4], $data, $calls];
}

$recorded = [];
foreach ($cases as [$kind, $data, $calls]) {
    $h = open($kind, $data, $path);
    $answers = [];
    foreach ($calls as $call) {
        $errors = [];
        $a = array_slice($call, 1);
        try {
            $answer = match ($call[0]) {
                'line' => stream_get_line($h, ...$a),
                'gets' => fgets($h, ...$a),
                'timeout' => stream_set_timeout($h, ...$a),
                'blocking' => stream_set_blocking($h, ...$a),
                'read' => fread($h, ...$a),
                'seek' => fseek($h, ...$a),
            };
        } catch (Throwable $e) {
            $answer = [$e::class, $e->getMessage()];
        }
        $answers[] = [$answer, is_resource($h) ? ftell($h) : null, is_resource($h) ? feof($h) : null, $errors];
    }
    $recorded[] = ['stream' => $kind, 'data' => $data, 'calls' => $calls, 'answers' => $answers];
}
unlink($path);

echo json_encode(['php' => \PHP_VERSION, 'cases' => $recorded], \JSON_THROW_ON_ERROR | \JSON_UNESCAPED_SLASHES), "\n";
