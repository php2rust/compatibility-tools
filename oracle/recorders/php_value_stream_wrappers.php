<?php

// Records user stream wrappers (stream_wrapper_register()) in PHP: which
// wrapper methods each stream function calls, its result, and the errors
// an error handler gets, for tests/stream_wrappers.rs in php2rs_compatibility_tools::value.
//
// "sequences" are drawn at random (with fixed seeds) over wrappers that
// answer normally, fail, answer short, or lack a method.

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

/** The bytes of a stream: every five name their position. */
function bytes(int $length): string
{
    $out = '';
    for ($i = 0; strlen($out) < $length; $i += 5) {
        $out .= sprintf('%04d|', $i / 5);
    }

    return substr($out, 0, $length);
}

abstract class Base
{
    /** @var resource|null */
    public $context;
    /** @var array<string, mixed> */
    public static array $script = [];
    /** @var resource|null */
    public static $seen;
    public string $data = '';
    public int $position = 0;

    protected function call(string $method, array $arguments): mixed
    {
        $GLOBALS['calls'][] = [$method, ...$arguments];
        $answer = self::$script[$method] ?? 'ok';
        if ('throw' === $answer) {
            throw new LogicException($method);
        }

        return $answer;
    }

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        self::$seen = $this->context;
        $this->data = bytes(self::$script['size'] ?? 10);

        return 'ok' === $this->call('open', [$path, $mode]);
    }

    public function stream_close(): void
    {
        $this->call('close', []);
    }

    public function url_stat(string $path, int $flags): array|false
    {
        self::$seen = $this->context;

        return 'ok' === $this->call('url_stat', [$path]) ? ['size' => 7, 'mode' => 33060] : false;
    }
}

trait Read
{
    public function stream_read(int $count): string|false
    {
        $answer = $this->call('read', [$count]);
        if ('fail' === $answer) {
            return false;
        }
        if ('over' === $answer && $this->position < strlen($this->data)) {
            $this->position += $count;

            return str_repeat('z', $count + 10);
        }
        $bytes = substr($this->data, max(0, $this->position), is_int($answer) ? min($answer, $count) : $count);
        $this->position += strlen($bytes);

        return $bytes;
    }
}

trait Write
{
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
}

trait Eof
{
    public function stream_eof(): bool
    {
        return match ($this->call('eof', [])) {
            'never' => false,
            'always' => true,
            default => $this->position >= strlen($this->data),
        };
    }
}

trait Tell
{
    public function stream_tell(): int|false
    {
        return 'fail' === $this->call('tell', []) ? false : $this->position;
    }
}

trait Seek
{
    public function stream_seek(int $offset, int $whence): bool
    {
        if ('ok' !== $this->call('seek', [$offset, $whence])) {
            return false;
        }
        $target = match ($whence) {
            SEEK_CUR => $this->position + $offset,
            SEEK_END => strlen($this->data) + $offset,
            default => $offset,
        };
        if ($target < 0) {
            return false;
        }
        $this->position = $target;

        return true;
    }
}

trait Flush
{
    public function stream_flush(): bool
    {
        return 'ok' === $this->call('flush', []);
    }
}

trait Stat
{
    public function stream_stat(): array|false
    {
        return 'ok' === $this->call('stat', []) ? ['size' => strlen($this->data), 'mode' => 33060, 'mtime' => '12'] : false;
    }
}

class Full extends Base
{
    use Read, Write, Eof, Tell, Seek, Flush, Stat;
}
class NoRead extends Base
{
    use Write, Eof, Tell, Seek, Flush, Stat;
}
class NoWrite extends Base
{
    use Read, Eof, Tell, Seek, Flush, Stat;
}
class NoEof extends Base
{
    use Read, Write, Tell, Seek, Flush, Stat;
}
class NoTell extends Base
{
    use Read, Write, Eof, Seek, Flush, Stat;
}
class NoSeek extends Base
{
    use Read, Write, Eof, Tell, Flush, Stat;
}
class NoFlush extends Base
{
    use Read, Write, Eof, Tell, Seek, Stat;
}
class NoStat extends Base
{
    use Read, Write, Eof, Tell, Seek, Flush;
}

const CLASSES = [Full::class, NoRead::class, NoWrite::class, NoEof::class, NoTell::class, NoSeek::class, NoFlush::class, NoStat::class];
foreach (CLASSES as $class) {
    stream_wrapper_register(strtolower($class), $class);
}

/** A result as the vectors show it: long strings by length and ends. */
function shown(mixed $value): mixed
{
    if (is_string($value) && strlen($value) > 24) {
        return ['length' => strlen($value), 'start' => substr($value, 0, 10), 'end' => substr($value, -10)];
    }
    if (is_resource($value)) {
        return get_debug_type($value);
    }

    return is_array($value) ? array_map(shown(...), $value) : $value;
}

/** Runs $f: its result or what it threw, the wrapper calls and the errors. */
function run(callable $f): array
{
    global $calls, $errors;
    $calls = $errors = [];
    try {
        $answer = ['result' => shown($f())];
    } catch (Throwable $e) {
        $answer = ['thrown' => [$e::class, $e->getMessage()]];
    }

    return $answer + ['calls' => $calls, 'errors' => $errors];
}

function stat_of(array|false $stat): array|false
{
    return $stat ? array_slice($stat, 13) : false;
}

function operate($stream, array $operation): mixed
{
    [$name, $a, $b] = $operation + [null, null, null];

    return match ($name) {
        'fread' => fread($stream, $a),
        'fwrite' => fwrite($stream, str_repeat('x', $a)),
        'fseek' => fseek($stream, $a, $b),
        'ftell' => ftell($stream),
        'feof' => feof($stream),
        'rewind' => rewind($stream),
        'fflush' => fflush($stream),
        'fstat' => stat_of(fstat($stream)),
        'stream_get_contents' => stream_get_contents($stream, $a, $b),
        'meta' => array_intersect_key(stream_get_meta_data($stream), array_flip(['timed_out', 'blocked', 'eof', 'wrapper_type', 'stream_type', 'mode', 'unread_bytes', 'seekable', 'uri'])),
        'fclose' => fclose($stream),
    };
}

/** Opens a stream and runs the operations, then drops the stream. */
function sequence(string $class, string $mode, array $script, array $operations): array
{
    Base::$script = $script;
    $stream = null;
    $steps = [run(function () use (&$stream, $class, $mode) {
        $stream = fopen(strtolower($class).'://p', $mode);

        return is_resource($stream);
    })];
    if (is_resource($stream)) {
        foreach ($operations as $operation) {
            $steps[] = run(fn () => operate($stream, $operation));
        }
        $steps[] = run(function () use (&$stream) {
            $stream = null;
        });
    }

    return ['class' => $class, 'mode' => $mode, 'script' => (object) $script, 'operations' => $operations, 'steps' => $steps];
}

function pick(array $from): mixed
{
    return $from[mt_rand(0, count($from) - 1)];
}

function draw(): array
{
    $script = ['size' => pick([0, 3, 10, 10, 23, 8192, 9000, 20000])];
    foreach (['read' => [3, 900, 5000, 'fail', 'over'], 'write' => ['fail', 'over', 0, 1500, 5000], 'eof' => ['never', 'always'], 'tell' => ['fail'], 'seek' => ['fail'], 'flush' => ['fail'], 'stat' => ['fail']] as $method => $answers) {
        if (0 === mt_rand(0, 4)) {
            $script[$method] = pick($answers);
        }
    }
    if (3 === ($script['read'] ?? null) && $script['size'] > 23) {
        $script['read'] = 900;
    }
    $operations = [];
    for ($i = mt_rand(3, 9); $i > 0; --$i) {
        $operations[] = match (mt_rand(0, 13)) {
            0, 1, 2, 3 => ['fread', pick([1, 2, 3, 5, 8, 100, 8192, 9000, 30000])],
            4, 5 => ['fwrite', pick([0, 1, 4, 9000, 20000])],
            6, 7, 8 => ['fseek', pick([-9, -2, -1, 0, 1, 2, 3, 5, 7, 10, 9001]), pick([SEEK_SET, SEEK_SET, SEEK_CUR, SEEK_CUR, SEEK_END])],
            9 => ['ftell'],
            10 => ['feof'],
            11 => [pick(['rewind', 'fflush', 'fstat', 'meta'])],
            12 => ['stream_get_contents', pick([null, null, -1, 0, 2, 6, 9000]), pick([-1, -1, 0, 2, 4])],
            13 => ['meta'],
        };
    }
    if (mt_rand(0, 1)) {
        $operations[] = ['fclose'];
    }

    return sequence(mt_rand(0, 1) ? Full::class : pick(CLASSES), pick(['r', 'rb', 'r+', 'w', 'a', 'a+']), $script, $operations);
}

$sequences = [];
foreach ([1 => 400, 2 => 400] as $seed => $count) {
    mt_srand($seed);
    for ($i = 0; $i < $count; ++$i) {
        $sequences[] = draw();
    }
}

// How much stream_get_contents() asks for at a time: from the size the
// wrapper's stream_stat() gives and the position, which writes move too.
$sizes = [];
foreach ([3 => 150, 4 => 150] as $seed => $count) {
    mt_srand($seed);
    for ($i = 0; $i < $count; ++$i) {
        $script = ['size' => mt_rand(0, 30000), 'read' => mt_rand(400, 8192)];
        if (0 === mt_rand(0, 3)) {
            $script['stat'] = 'fail';
        }
        $sizes[] = sequence(Full::class, 'r+', $script, [['fwrite', mt_rand(0, 1) ? mt_rand(1, 30000) : 0], ['fread', mt_rand(1, 3000)], ['stream_get_contents', null, -1]]);
    }
}

// What throws, one method or one handler at a time.
$throws = [];
foreach (['open' => [], 'read' => [['fread', 3]], 'eof' => [['fread', 3], ['ftell'], ['fread', 2]], 'write' => [['fwrite', 2]], 'seek' => [['fseek', 3, 0], ['ftell']], 'tell' => [['fseek', 3, 0], ['ftell']], 'stat' => [['fstat'], ['stream_get_contents', null, -1]], 'flush' => [['fflush'], ['fwrite', 1], ['fclose'], ['ftell']], 'close' => [['fclose'], ['ftell']]] as $method => $operations) {
    $throws[] = sequence(Full::class, 'r+', [$method => 'throw'], $operations);
}
$throws[] = sequence(Full::class, 'r+', ['read' => 'throw'], [['stream_get_contents', null, -1], ['stream_get_contents', 4, -1]]);
$throws[] = sequence(Full::class, 'r+', ['eof' => 'throw'], [['feof'], ['meta'], ['stream_get_contents', 4, -1]]);

$throwing = true;
$handler_throws = [
    sequence(Full::class, 'r', ['open' => 'fail'], []),
    sequence(Full::class, 'r+', ['write' => 'over'], [['fwrite', 3], ['ftell']]),
    sequence(Full::class, 'r+', ['read' => 'over'], [['fread', 3], ['ftell'], ['fread', 3]]),
    sequence(NoRead::class, 'r+', [], [['fread', 3], ['stream_get_contents', null, -1]]),
    sequence(NoEof::class, 'r+', [], [['feof'], ['fread', 3], ['ftell']]),
    sequence(NoSeek::class, 'r+', [], [['fseek', 3, 0], ['rewind']]),
    sequence(NoStat::class, 'r+', [], [['fstat'], ['stream_get_contents', null, -1]]),
];
$throwing = false;

// Registration, names and whole-file functions, in one script.
$open = function (string $name, string $mode = 'r'): bool {
    return is_resource(fopen($name, $mode));
};
$functions = [
    'stream_wrapper_register' => fn ($name) => stream_wrapper_register($name, Full::class),
    'stream_wrapper_unregister' => stream_wrapper_unregister(...),
    'stream_wrapper_restore' => stream_wrapper_restore(...),
    'stream_get_wrappers' => stream_get_wrappers(...),
    'fopen' => $open,
    'file_get_contents' => fn ($name, $offset = 0, $length = null) => file_get_contents($name, false, null, $offset, $length),
    'stat' => fn ($name) => stat_of(stat($name)),
];
$registry = [];
foreach ([
    [[], 'stream_get_wrappers'],
    [[], 'stream_wrapper_register', 'full'],
    [[], 'stream_wrapper_register', 'php'],
    [[], 'stream_wrapper_register', 'http'],
    [[], 'stream_wrapper_register', 'a b'],
    [[], 'stream_wrapper_register', 'a_b'],
    [[], 'stream_wrapper_register', 'a+b-c.9'],
    [[], 'fopen', 'a+b-c.9://x'],
    [[], 'stream_wrapper_register', 'q'],
    [[], 'fopen', 'q://x'],
    [[], 'stream_wrapper_register', 'MiXed'],
    [[], 'fopen', 'MiXed://x'],
    [[], 'fopen', 'mixed://x'],
    [[], 'fopen', 'MIXED://x'],
    [[], 'fopen', 'FULL://x'],
    [[], 'fopen', 'full:x'],
    [[], 'fopen', 'nope://x'],
    [[], 'fopen', 'nope://x', 'w'],
    [[], 'fopen', 'nope://x', 'zz'],
    [['open' => 'fail'], 'fopen', 'full://x'],
    [[], 'stream_wrapper_unregister', 'nope'],
    [[], 'stream_wrapper_unregister', 'FULL'],
    [[], 'stream_wrapper_unregister', 'MiXed'],
    [[], 'fopen', 'MiXed://x'],
    [[], 'stream_wrapper_restore', 'MiXed'],
    [[], 'stream_wrapper_restore', 'full'],
    [[], 'stream_wrapper_restore', 'php'],
    [[], 'stream_wrapper_unregister', 'php'],
    [[], 'stream_wrapper_unregister', 'php'],
    [[], 'fopen', 'php://memory'],
    [[], 'stream_wrapper_register', 'php'],
    [[], 'fopen', 'php://memory'],
    [[], 'stream_wrapper_restore', 'php'],
    [[], 'fopen', 'php://memory'],
    [[], 'stream_wrapper_unregister', 'data'],
    [[], 'fopen', 'data:,x'],
    [[], 'fopen', 'data://text/plain,x'],
    [[], 'stream_wrapper_restore', 'data'],
    [[], 'fopen', 'data:,x'],
    [[], 'stream_get_wrappers'],
    [[], 'file_get_contents', 'full://x'],
    [['size' => 20000], 'file_get_contents', 'full://x'],
    [['size' => 20000], 'file_get_contents', 'full://x', 5, 9000],
    [[], 'file_get_contents', 'full://x', 4],
    [[], 'file_get_contents', 'full://x', 4, 3],
    [[], 'file_get_contents', 'full://x', 0, 0],
    [[], 'file_get_contents', 'full://x', -3],
    [[], 'file_get_contents', 'full://x', 0, -1],
    [['seek' => 'fail'], 'file_get_contents', 'full://x', 4],
    [['read' => 'fail'], 'file_get_contents', 'full://x'],
    [['open' => 'fail'], 'file_get_contents', 'full://x'],
    [['read' => 'throw'], 'file_get_contents', 'full://x'],
    [['close' => 'throw'], 'file_get_contents', 'full://x'],
    [[], 'file_get_contents', 'nostat://x'],
    [[], 'file_get_contents', 'noseek://x', 4],
    [[], 'file_get_contents', 'notell://x', 4],
    [[], 'file_get_contents', 'noread://x'],
    [['read' => 'over'], 'file_get_contents', 'full://x'],
    [[], 'stat', 'full://x'],
    [['url_stat' => 'fail'], 'stat', 'full://x'],
    [['url_stat' => 'throw'], 'stat', 'full://x'],
] as $step) {
    [$script, $function] = $step;
    Base::$script = $script;
    clearstatcache();
    $registry[] = ['script' => (object) $script, 'function' => $function, 'arguments' => array_slice($step, 2)]
        + run(fn () => $functions[$function](...array_slice($step, 2)));
}

// Contexts: what a wrapper sees as $context, and what a stream's own is.
Base::$script = [];
$contexts = [];
$context = stream_context_create(['full' => ['k' => 5]]);
$contexts['type'] = [get_resource_type($context), get_debug_type($context), is_resource($context)];
$stream = fopen('full://x', 'r', false, $context);
$contexts['same'] = Base::$seen === $context;
stream_context_set_option($context, 'full', 'late', 6);
stream_context_set_option($stream, 'full', 'own', 7);
$contexts['given'] = stream_context_get_options($context);
$contexts['of_stream'] = stream_context_get_options($stream);
$first = fopen('full://x', 'r');
$default = Base::$seen;
$contexts['default_type'] = get_debug_type($default);
$second = fopen('full://x', 'r');
$contexts['default_same'] = Base::$seen === $default;
$contexts['default_is_default'] = stream_context_get_default() === $default;
stat('full://context');
$contexts['stat'] = get_debug_type(Base::$seen);
$contexts['memory'] = stream_context_get_options(fopen('php://memory', 'r', false, $context));
foreach ([
    'create_int_wrapper' => fn () => stream_context_create([5 => ['k' => 1]]),
    'create_not_array' => fn () => stream_context_create(['a' => 5]),
    'create_empty' => fn () => stream_context_get_options(stream_context_create()),
    'stream_as_context' => fn () => fopen('full://x', 'r', false, fopen('php://memory', 'r')),
    'contents_stream_as_context' => fn () => file_get_contents('full://x', false, fopen('php://memory', 'r')),
    'fread_context' => fn () => fread($context, 3),
    'fclose_context' => fn () => fclose($context),
    'feof_context' => fn () => feof($context),
    'meta_context' => fn () => stream_get_meta_data($context),
    'fstat_context' => fn () => fstat($context),
] as $name => $f) {
    $contexts['runs'][$name] = run($f);
}

// fstat() on this module's own streams; a file's inode and times vary.
$fstat = [];
foreach (['php://memory', 'php://temp', 'data:,abc'] as $uri) {
    foreach (['r', 'r+', 'w', 'a'] as $mode) {
        $stream = fopen($uri, $mode);
        @fwrite($stream, 'hello');
        $fstat[] = [$uri, $mode, fstat($stream)];
    }
}
$fflush = [];
foreach (['php://memory', 'php://temp', 'data:,abc'] as $uri) {
    $fflush[$uri] = fflush(fopen($uri, 'r'));
}
$file = tempnam(sys_get_temp_dir(), 'rec');
file_put_contents($file, 'abc');
$stream = fopen($file, 'r+');
$before = stat_of(fstat($stream));
fwrite($stream, 'abcdef');
$file_stat = ['mode' => $before['mode'], 'nlink' => $before['nlink'], 'rdev' => $before['rdev'], 'size' => $before['size'], 'size_after' => fstat($stream)['size']];

// The level of each error the module's own streams raise.
$levels = [];
$write_only = fopen($file, 'w');
$read_only = fopen($file, 'r');
foreach ([
    'fread' => fn () => fread($write_only, 2),
    'stream_get_contents' => fn () => stream_get_contents($write_only),
    'fwrite' => fn () => fwrite($read_only, 'x'),
    'fwrite_data' => fn () => fwrite(fopen('data:,x', 'r'), 'x'),
    'seek' => fn () => stream_get_contents(fopen('data:,x', 'r'), -1, 9),
    'php' => fn () => fopen('php://zzz', 'r'),
    'data' => fn () => fopen('data:x', 'r'),
    'missing' => fn () => fopen('/no/such', 'r'),
    'mode' => fn () => fopen('/no/such', 'zz'),
    'options' => fn () => stream_context_set_option($context, ['a' => ['b' => 1]]),
] as $name => $f) {
    $levels[$name] = run($f);
    $throwing = true;
    $levels[$name.' throwing'] = run($f);
    $throwing = false;
}
$fflush['file r'] = fflush($read_only);
$fflush['file w'] = fflush($write_only);
unlink($file);
$throwing = true;
$set = stream_context_create();
run(fn () => stream_context_set_option($set, ['a' => ['b' => 1]]));
$throwing = false;
$contexts['set_when_handler_throws'] = stream_context_get_options($set);

echo json_encode([
    'php' => PHP_VERSION,
    'sequences' => $sequences,
    'sizes' => $sizes,
    'throws' => $throws,
    'handler_throws' => $handler_throws,
    'registry' => $registry,
    'contexts' => $contexts,
    'fstat' => $fstat,
    'fstat_file' => $file_stat,
    'levels' => $levels,
    'fflush' => $fflush,
], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
