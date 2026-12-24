<?php

// Records user stream wrappers that use the stream they are called for, and
// an error handler that does so for the wrapper's error, in PHP: what each
// call answers, in which order the methods run, and the stream afterwards,
// for tests/stream_reentry.rs in php2rs_compatibility_tools::value.
//
// A case runs operations on a stream. Its hook fires once: when the wrapper
// method (or the error handler) named is entered for the nth time, or is
// about to return, it runs operations on the same stream.
//
// Two things have no answer in PHP, and a case ends where it comes to one
// ("refused"). Reading from the wrapper while another read of the stream is
// on its way overwrites PHP's read buffer (the bytes come out in the wrong
// order, some were never read, a later stream_read() gets a negative
// $count). Closing the stream while one of its methods runs uses freed
// memory, and mostly ends in a segmentation fault.

ini_set('display_errors', '0');

/** The calls, errors and hooked operations of a step, in order. */
$log = [];
$hook = null;
$stream = null;
/** Whether the hook fired inside a read. */
$filling = false;
/** Where the log ends once PHP has no answer. */
$end = null;

final class Refused extends Exception
{
}

/** Whether what comes last in the log belongs to a read: its method, the
 * stream_eof() that follows it, or the error of either. */
function filling(string $place): bool
{
    global $log;
    if (str_ends_with($place, ' read')) {
        return true;
    }
    $before = array_reverse($log);
    if (str_ends_with($place, ' eof') || ('handler' === $place && str_contains($before[0][2], 'stream_eof'))) {
        array_shift($before);
    } elseif ('handler' !== $place || !str_contains($before[0][2], 'stream_read')) {
        return false;
    }
    while ('error' === ($before[0][0] ?? null) && str_contains($before[0][2], 'stream_read')) {
        array_shift($before);
    }

    return ['call', 'read'] === array_slice($before[0] ?? [], 0, 2) && 'fail' !== (Base::$script['read'] ?? null);
}

/** Runs the hook if it is due at $place. */
function hooked(string $place): void
{
    global $hook, $log, $filling, $end;
    if (null === $hook || $hook['place'] !== $place || --$hook['nth'] > 0) {
        return;
    }
    $operations = $hook['operations'];
    $hook = null;
    $filling = filling($place);
    foreach ($operations as $operation) {
        $log[] = ['enter', $operation[0]];
        $answer = 'fclose' === $operation[0] && is_resource($GLOBALS['stream']) ? ['refused'] : answer($operation);
        $log[] = ['leave', ...$answer];
        if (['refused'] === $answer) {
            $end = count($log);
            break;
        }
    }
    $filling = false;
}

/** An operation's result, or what it threw. */
function answer(array $operation): array
{
    global $stream;
    try {
        return ['result', shown(operate($stream, $operation))];
    } catch (Refused) {
        return ['refused'];
    } catch (Throwable $e) {
        return ['thrown', $e::class, $e->getMessage()];
    }
}

set_error_handler(function (int $level, string $message): bool {
    $GLOBALS['log'][] = ['error', $level, $message];
    hooked('handler');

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
    public string $data = '';
    public int $position = 0;

    protected function call(string $method, array $arguments, callable $body): mixed
    {
        $GLOBALS['log'][] = ['call', $method, ...$arguments];
        hooked("before $method");
        $answer = self::$script[$method] ?? 'ok';
        if ('throw' === $answer) {
            throw new LogicException($method);
        }
        $answer = $body($answer);
        hooked("after $method");

        return $answer;
    }

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        $this->data = bytes(self::$script['size'] ?? 10);

        return true;
    }

    public function stream_read(int $count): string|false
    {
        if ($GLOBALS['filling']) {
            throw new Refused();
        }

        return $this->call('read', [$count], function ($answer) use ($count) {
            if ('fail' === $answer) {
                return false;
            }
            if ('over' === $answer && $this->position < strlen($this->data)) {
                $this->position += $count;

                return str_repeat('z', $count + 10);
            }
            $bytes = substr($this->data, $this->position, is_int($answer) ? min($answer, $count) : $count);
            $this->position += strlen($bytes);

            return $bytes;
        });
    }

    public function stream_write(string $data): int|false
    {
        return $this->call('write', [strlen($data)], function ($answer) use ($data) {
            $written = match ($answer) {
                'ok' => strlen($data),
                'fail' => false,
                'over' => strlen($data) + 5,
                default => min($answer, strlen($data)),
            };
            $kept = min((int) $written, strlen($data));
            $this->data = substr($this->data, 0, $this->position).substr($data, 0, $kept).substr($this->data, $this->position + $kept);
            $this->position += $kept;

            return $written;
        });
    }

    public function stream_tell(): int|false
    {
        return $this->call('tell', [], fn () => $this->position);
    }

    public function stream_flush(): bool
    {
        return $this->call('flush', [], fn ($answer) => 'ok' === $answer);
    }

    public function stream_stat(): array|false
    {
        return $this->call('stat', [], fn () => ['size' => strlen($this->data)]);
    }

    public function stream_close(): void
    {
        $this->call('close', [], fn () => null);
    }
}

trait Eof
{
    public function stream_eof(): bool
    {
        return $this->call('eof', [], fn () => $this->position >= strlen($this->data));
    }
}

trait Seek
{
    public function stream_seek(int $offset, int $whence): bool
    {
        return $this->call('seek', [$offset, $whence], function ($answer) use ($offset, $whence) {
            $target = SEEK_END === $whence ? strlen($this->data) + $offset : $offset;
            if ('ok' !== $answer || $target < 0) {
                return false;
            }
            $this->position = min($target, strlen($this->data));

            return true;
        });
    }
}

class Full extends Base
{
    use Eof, Seek;
}
class NoEof extends Base
{
    use Seek;
}
class NoSeek extends Base
{
    use Eof;
}

foreach ([Full::class, NoEof::class, NoSeek::class] as $class) {
    stream_wrapper_register(strtolower($class), $class);
}

/** A result as the vectors show it: long strings by length and ends. */
function shown(mixed $value): mixed
{
    if (is_string($value) && strlen($value) > 24) {
        return ['length' => strlen($value), 'start' => substr($value, 0, 10), 'end' => substr($value, -10)];
    }

    return $value;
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
        'fstat' => fstat($stream)['size'],
        'stream_get_contents' => stream_get_contents($stream, $a, $b),
        'meta' => array_intersect_key(stream_get_meta_data($stream), array_flip(['eof', 'unread_bytes', 'seekable'])),
        'fclose' => fclose($stream),
        'is_resource' => is_resource($stream),
        'unregister' => stream_wrapper_unregister($a),
        'register' => stream_wrapper_register($a, Full::class),
        'other' => other($a),
    };
}

/** Opens, reads and closes another stream of a wrapper still registered. */
function other(string $wrapper): string|false|null
{
    global $filling;
    if (!in_array($wrapper, stream_get_wrappers(), true)) {
        return null;
    }
    $outer = $filling;
    $filling = false;
    try {
        $other = fopen("$wrapper://q", 'r');
        $read = fread($other, 3);
        fclose($other);

        return $read;
    } finally {
        $filling = $outer;
    }
}

/** Runs a case: each operation's answer and log. */
function record(string $class, array $script, array $hooked, array $operations): array
{
    global $hook, $log, $stream, $end;
    $wrapper = strtolower($class);
    // A hook may have left the name to no class, or to another one.
    if (in_array($wrapper, stream_get_wrappers(), true)) {
        stream_wrapper_unregister($wrapper);
    }
    stream_wrapper_register($wrapper, $class);
    Base::$script = $script;
    $hook = $end = null;
    $stream = fopen("$wrapper://p", 'r+');
    $hook = $hooked;
    $steps = [];
    foreach ($operations as $operation) {
        $log = [];
        $answer = answer($operation);
        if (null !== $end) {
            $steps[] = ['log' => array_slice($log, 0, $end)];
            break;
        }
        $steps[] = ['answer' => $answer, 'log' => $log];
    }
    $fired = null === $hook;
    $hook = null;
    $log = [];
    try {
        $stream = null;
    } catch (LogicException) {
        // What stream_close() threw: nothing is returned to compare.
    }
    if (null === $end) {
        $steps[] = ['log' => $log];
    }

    return ['class' => $class, 'script' => (object) $script, 'hook' => $hooked, 'operations' => $operations, 'steps' => $steps, 'fired' => $fired];
}

function pick(array $from): mixed
{
    return $from[mt_rand(0, count($from) - 1)];
}

function draw_operation(bool $inner, string $wrapper): array
{
    return match (mt_rand(0, $inner ? 17 : 12)) {
        0, 1, 2 => ['fread', pick([1, 2, 3, 5, 8, 100, 8192, 9000])],
        3, 4 => ['fwrite', pick([1, 4, 9000])],
        5, 6 => ['fseek', pick([-9, -1, 0, 1, 2, 3, 5, 7, 9001]), pick([SEEK_SET, SEEK_CUR, SEEK_END])],
        7 => ['ftell'],
        8 => ['feof'],
        9 => [pick(['rewind', 'fflush', 'fstat'])],
        10, 11 => ['stream_get_contents', pick([null, 2, 6, 9000]), pick([-1, -1, 0, 4])],
        12 => ['meta'],
        13 => ['fclose'],
        14 => ['is_resource'],
        15 => ['unregister', $wrapper],
        16 => ['register', $wrapper],
        17 => ['other', $wrapper],
    };
}

/** A random case, drawn again until its hook fires. */
function draw(): array
{
    do {
        $script = ['size' => pick([0, 3, 10, 10, 23, 8192, 9000, 20000])];
        foreach (['read' => [3, 900, 5000, 'fail', 'over'], 'write' => ['fail', 'over', 0, 1500], 'seek' => ['fail'], 'flush' => ['fail']] as $method => $answers) {
            if (0 === mt_rand(0, 4)) {
                $script[$method] = pick($answers);
            }
        }
        if (0 === mt_rand(0, 7)) {
            $script[pick(['read', 'eof', 'write', 'seek', 'tell', 'flush', 'stat', 'close'])] = 'throw';
        }
        if (3 === ($script['read'] ?? null) && $script['size'] > 23) {
            $script['read'] = 900;
        }
        $class = pick(['Full', 'Full', 'NoEof', 'NoSeek']);
        $place = 0 === mt_rand(0, 4) ? 'handler' : pick(['before', 'after']).' '.pick(['read', 'read', 'eof', 'eof', 'write', 'seek', 'tell', 'flush', 'stat', 'close']);
        $hook = ['place' => $place, 'nth' => pick([1, 1, 2, 3]), 'operations' => []];
        for ($i = mt_rand(1, 3); $i > 0; --$i) {
            $hook['operations'][] = draw_operation(true, strtolower($class));
        }
        $operations = [];
        for ($i = mt_rand(2, 6); $i > 0; --$i) {
            $operations[] = draw_operation(false, strtolower($class));
        }
        array_push($operations, ['meta'], ['ftell'], ['fread', 4], ['ftell'], ['fclose']);
        $case = record($class, $script, $hook, $operations);
    } while (!$case['fired']);

    return $case;
}

// The last seed found a rule the others do not reach: a throw of the seek
// before a write leaves the stream to be flushed.
$seeds = isset($argv[2]) ? range((int) $argv[1], $argv[1] + $argv[2] - 1) : [...range(1, 1500), 100272];
$cases = [];
foreach ($seeds as $seed) {
    mt_srand($seed);
    $cases[] = draw();
}
echo json_encode($cases, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
