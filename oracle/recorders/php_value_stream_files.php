<?php

// Records the functions that take names of user stream wrappers (rename(),
// unlink(), copy(), file_put_contents(), file_exists(), is_file(),
// is_dir(), is_link(), filetype(), filesize(), filemtime()) and
// stream_copy_to_stream() in PHP: which wrapper methods each calls, its
// result, and the errors an error handler gets, for
// tests/value/stream_files.rs in php2rs_compatibility_tools.
//
// The cases are drawn at random with fixed seeds. A script gives each
// method's answers in order; the last one repeats.

ini_set('display_errors', '0');

$calls = [];
$errors = [];
$throwing = false;
set_error_handler(function (int $level, string $message) use (&$errors, &$throwing): bool {
    $errors[] = [$level, $message];
    if ($throwing) {
        throw new RuntimeException("handler: $message");
    }

    return true;
});

abstract class Base
{
    /** @var resource|null */
    public $context;
    /** @var array<string, list<mixed>> */
    public static array $script = [];
    public static int $size = 0;
    private int $position = 0;

    protected function call(string $method, array $arguments): mixed
    {
        $GLOBALS['calls'][] = [$method, ...$arguments];
        $answers = self::$script[$method] ?? ['ok'];
        $answer = $answers[0];
        if (count($answers) > 1) {
            array_shift(self::$script[$method]);
        }
        if ('throw' === $answer) {
            throw new LogicException($method);
        }

        return $answer;
    }

    protected function context(): mixed
    {
        return null === $this->context ? null : stream_context_get_options($this->context);
    }

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        return 'ok' === $this->call('open', [$path, $mode, $this->context()]);
    }

    public function stream_read(int $count): string|false
    {
        $answer = $this->call('read', [$count]);
        if ('fail' === $answer) {
            return false;
        }
        $length = min(self::$size - $this->position, is_int($answer) ? min($answer, $count) : $count);
        $this->position += $length;

        return str_repeat('r', $length);
    }

    public function stream_eof(): bool
    {
        $this->call('eof', []);

        return $this->position >= self::$size;
    }

    public function stream_write(string $data): int|false
    {
        $answer = $this->call('write', [strlen($data)]);

        return match ($answer) {
            'ok' => strlen($data),
            'fail' => false,
            'over' => strlen($data) + 5,
            default => min($answer, strlen($data)),
        };
    }

    public function stream_seek(int $offset, int $whence): bool
    {
        if ('ok' !== $this->call('seek', [$offset, $whence]) || SEEK_SET !== $whence) {
            return false;
        }
        $this->position = min($offset, self::$size);

        return true;
    }

    public function stream_tell(): int
    {
        $this->call('tell', []);

        return $this->position;
    }

    public function stream_flush(): bool
    {
        return 'ok' === $this->call('flush', []);
    }

    public function stream_close(): void
    {
        $this->call('close', []);
    }
}

class Full extends Base
{
    public function rename(string $from, string $to): mixed
    {
        $answer = $this->call('rename', [$from, $to, $this->context()]);

        return 'ok' === $answer;
    }

    public function unlink(string $path): mixed
    {
        $answer = $this->call('unlink', [$path, $this->context()]);

        return 'ok' === $answer;
    }

    public function url_stat(string $path, int $flags): array|false
    {
        $answer = $this->call('url_stat', [$path, $this->context()]);

        return is_array($answer) ? $answer : false;
    }
}
class None extends Base
{
}

stream_wrapper_register('full', Full::class);
stream_wrapper_register('other', Full::class);
stream_wrapper_register('none', None::class);

/** Runs $f: its result or what it threw, the wrapper calls and the errors. */
function run(callable $f): array
{
    global $calls, $errors;
    $calls = $errors = [];
    try {
        $answer = ['result' => $f()];
    } catch (Throwable $e) {
        $answer = ['thrown' => [$e::class, $e->getMessage()]];
    }

    return $answer + ['calls' => $calls, 'errors' => $errors];
}

function pick(array $choices): mixed
{
    return $choices[mt_rand(0, count($choices) - 1)];
}

function one_in(int $n): bool
{
    return 1 === mt_rand(1, $n);
}

/** Some answers of each method, most of them "ok". */
function script(array $choices): array
{
    $script = [];
    foreach ($choices as $method => $answers) {
        if (one_in(3)) {
            $script[$method] = array_map(fn () => pick(['ok', ...$answers]), range(1, mt_rand(1, 3)));
            $last = array_key_last($script[$method]);
            // A short answer that repeats makes thousands of calls.
            if (is_int($script[$method][$last]) && 0 !== $script[$method][$last]) {
                $script[$method][$last] = 'ok';
            }
        }
    }

    return $script;
}

const STREAM = [
    'open' => ['fail', 'throw'],
    'read' => ['fail', 'throw', 0, 1, 7, 5000],
    'write' => ['fail', 'throw', 'over', 0, 1, 7, 5000],
    'flush' => ['fail', 'throw'],
    'close' => ['throw'],
    'seek' => ['fail', 'throw'],
];

function url_stats(): array
{
    return array_map(function () {
        if (one_in(3)) {
            return pick(['fail', 'fail', 'throw']);
        }
        $stat = [
            'dev' => pick([0, 3]),
            'ino' => pick([0, 8, 8, 9]),
            'mode' => pick([0, 0100644, 0100644, 0100644, 0040755, 0120777, 0010600, 0020600, 0060600, 0140600, 0644]),
            'size' => pick([0, 7, 70000]),
            'mtime' => pick([0, 1766700000]),
        ];

        return one_in(4) ? array_diff_key($stat, [pick(array_keys($stat)) => 0]) : $stat;
    }, range(1, mt_rand(1, 2)));
}

function name(): string
{
    return pick(['full', 'full', 'full', 'full', 'full', 'other', 'none', 'FULL']).'://'.pick(['a', 'b', 'dir/a']);
}

function named_case(): array
{
    global $throwing;
    $function = pick(['rename', 'unlink', 'copy', 'copy', 'copy', 'file_put_contents', 'file_put_contents', 'file_exists', 'is_file', 'is_dir', 'is_link', 'filetype', 'filesize', 'filemtime']);
    $names = [name()];
    if (in_array($function, ['rename', 'copy'], true)) {
        $names[] = one_in(6) ? $names[0] : name();
    }
    if ('rename' === $function && one_in(6)) {
        $names[mt_rand(0, 1)] = pick(['/plain/name', 'unknown://a', 'file:///plain/name']);
    }
    $case = [
        'function' => $function,
        'names' => $names,
        'size' => pick([0, 10, 8191, 8192, 8193, 20000]),
        'flags' => 'file_put_contents' === $function ? pick([0, 0, 0, FILE_APPEND, LOCK_EX]) : 0,
        'context' => one_in(3),
        'throwing' => one_in(3),
        'script' => script(STREAM + ['rename' => ['fail', 'throw'], 'unlink' => ['fail', 'throw']]) + ['url_stat' => url_stats()],
    ];
    Base::$script = $case['script'];
    Base::$size = $case['size'];
    $throwing = $case['throwing'];
    clearstatcache();
    $context = $case['context'] ? [stream_context_create(['full' => ['a' => 1]])] : [];
    $case['answer'] = run(fn () => match ($function) {
        'rename', 'unlink', 'copy' => $function(...$names, ...$context),
        'file_put_contents' => file_put_contents($names[0], str_repeat('x', $case['size']), $case['flags'], ...$context),
        default => $function($names[0]),
    });
    $throwing = false;

    return $case;
}

/** Opens one end of a copy. */
function end_of_copy(string $kind, int $size)
{
    if ('user' === $kind) {
        return fopen('full://p', 'r+');
    }
    $stream = 'memory' === $kind ? fopen('php://memory', 'w+') : tmpfile();
    fwrite($stream, str_repeat('m', $size));
    rewind($stream);

    return $stream;
}

function copy_case(): array
{
    global $throwing;
    $kinds = pick([['user', 'user'], ['user', 'user'], ['user', 'memory'], ['memory', 'user'], ['memory', 'memory'], ['file', 'user'], ['user', 'file']]);
    $script = script(STREAM);
    unset($script['open'], $script['close']);
    if ('file' === $kinds[0] && [] !== array_filter($script['write'] ?? [], is_int(...))) {
        // Not ported: PHP writes a file as a whole, which shows after a
        // short write.
        unset($script['write']);
    }
    $case = [
        'kinds' => $kinds,
        'size' => pick([0, 10, 100, 8191, 8192, 8193, 20000]),
        'length' => pick([null, null, null, -1, 0, 1, 10, 100, 8192, 9000, 30000]),
        'offset' => pick([0, 0, 0, 0, 3, 50, 9000, -1]),
        'read_first' => pick([[0, 0], [0, 0], [4, 0], [0, 4], [4, 4]]),
        'throwing' => one_in(3),
        'script' => $script,
    ];
    Base::$script = [];
    Base::$size = $case['size'];
    $from = end_of_copy($kinds[0], $case['size']);
    $to = end_of_copy($kinds[1], 20);
    foreach ([$from, $to] as $i => $stream) {
        if ($case['read_first'][$i] > 0) {
            fread($stream, $case['read_first'][$i]);
        }
    }
    Base::$script = $script;
    $throwing = $case['throwing'];
    $case['answer'] = run(fn () => stream_copy_to_stream($from, $to, $case['length'], $case['offset']));
    $throwing = false;
    Base::$script = [];
    $result = $case['answer']['result'] ?? null;
    if (null === $result || (false === $result && $kinds !== ['user', 'user'])) {
        // Not ported: the state of the streams after a throw, and how far a
        // stream of PHP's own is after a failure.
        return $case;
    }
    $case['after'] = run(fn () => [ftell($from), ftell($to), strlen((string) fread($from, 5)), feof($from), fclose($from), fclose($to)]);

    return $case;
}

$out = [];
foreach (['named' => 'named_case', 'copies' => 'copy_case'] as $key => $draw) {
    mt_srand((int) ($argv[1] ?? 1));
    $out[$key] = [];
    for ($i = 0; $i < (int) ($argv[2] ?? 400); ++$i) {
        $out[$key][] = $draw();
    }
}

echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
