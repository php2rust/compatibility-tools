<?php

// Records stream_select() with $read alone for the module value: its stream
// module: on the built-in streams without a socket, and on the streams of a
// wrapper class, whose stream_cast() answers in each way. Every case gives
// the streams, and what stream_select() answered: the result, which streams
// are left in $read, the calls of stream_cast() with their argument, the
// warnings and the exceptions, in order. The streams stream_cast() returns
// are kept open: PHP closes one that nothing else holds before it selects.
//
// Run by `scripts/record.sh value-stream-select`.

class Cast
{
    public $context;
    public static array $events = [];
    public static array $streams = [];
    public static array $kept = [];
    private string $kind;
    private mixed $same = null;

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        $this->kind = substr($path, 7);

        return true;
    }

    public function stream_read(int $count): string
    {
        return 'abcdef';
    }

    public function stream_eof(): bool
    {
        return false;
    }

    public function stream_cast(int $as): mixed
    {
        self::$events[] = ['cast', $this->kind, $as];
        [$kind] = explode('/', $this->kind);

        return self::$kept[] = match ($kind) {
            'false' => false,
            'true' => true,
            'null' => null,
            'int' => 5,
            'string' => 'x',
            'throws' => throw new RuntimeException('cast', 3),
            'self' => self::$streams[0],
            'closed' => (static function () {
                $f = fopen('php://memory', 'r+');
                fclose($f);

                return $f;
            })(),
            'context' => stream_context_create(),
            'other' => fopen('cast://temp', 'r'),
            'other-false' => fopen('cast://false', 'r'),
            // The same stream in each call, or a new one.
            'same' => $this->same ??= self::open(explode('/', $this->kind)[1]),
            default => self::open($kind),
        };
    }

    public static function open(string $kind): mixed
    {
        return match ($kind) {
            'temp' => fopen('php://temp', 'r+'),
            'temp-data' => (static function () {
                $f = fopen('php://temp', 'r+');
                fwrite($f, 'abc');

                return $f;
            })(),
            'temp-small' => fopen('php://temp/maxmemory:0', 'r+'),
            'memory' => fopen('php://memory', 'r+'),
            'data' => fopen('data:,abc', 'r'),
            'file' => fopen(__FILE__, 'r'),
            'file-end' => (static function () {
                $f = fopen(__FILE__, 'r');
                fseek($f, 0, \SEEK_END);

                return $f;
            })(),
        };
    }
}

class NoCast
{
    public $context;

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        return true;
    }
}

stream_wrapper_register('cast', Cast::class);
stream_wrapper_register('nocast', NoCast::class);

$single = ['temp', 'temp-data', 'temp-small', 'memory', 'data', 'file', 'file-end', 'closed', 'context', 'nocast'];
foreach (['temp', 'temp-data', 'temp-small', 'memory', 'data', 'file', 'false', 'true', 'null', 'int', 'string', 'throws', 'self', 'closed', 'context', 'other', 'other-false', 'same/temp', 'same/temp-data', 'same/data', 'same/file', 'same/memory'] as $kind) {
    $single[] = "cast://$kind";
}
$cases = array_map(static fn ($kind) => [[$kind], 'r'], $single);
foreach ([
    [],
    ['cast://temp', 'cast://temp/2'],
    ['cast://false', 'cast://temp'],
    ['cast://temp', 'cast://false'],
    ['cast://false', 'cast://false/2'],
    ['cast://temp', 'nocast'],
    ['memory', 'temp'],
    ['temp', 'memory'],
    ['memory', 'memory'],
    ['file', 'temp', 'cast://file'],
    ['cast://throws', 'temp'],
    ['temp', 'cast://throws'],
    ['cast://throws', 'cast://temp'],
    ['cast://throws', 'cast://throws/2'],
    ['closed', 'temp'],
    ['temp', 'closed'],
    ['cast://memory', 'temp'],
    ['data', 'temp'],
    ['cast://true', 'temp'],
    ['cast://null', 'temp'],
    ['cast://closed', 'temp'],
    ['cast://context', 'temp'],
    ['cast://self', 'temp'],
    ['context', 'temp'],
    ['nocast', 'temp'],
    ['cast://closed', 'cast://temp'],
    ['cast://temp', 'cast://closed'],
    ['closed', 'cast://temp'],
    ['closed', 'memory', 'temp'],
    ['memory', 'closed', 'temp'],
    ['cast://other', 'cast://other-false'],
    ['closed', 'context', 'temp'],
    ['cast://same/temp', 'cast://same/temp/2'],
    ['cast://false', 'cast://same/temp'],
    ['cast://same/temp', 'cast://false'],
    ['cast://same/temp', 'cast://temp', 'temp'],
    ['cast://same/temp', 'cast://throws'],
    ['cast://same/temp', 'closed'],
    ['nocast', 'cast://same/file', 'memory'],
] as $kinds) {
    $cases[] = [$kinds, 'r'];
}
// With bytes in the stream's read buffer.
foreach ([['cast://false'], ['cast://temp'], ['nocast'], ['cast://throws'], ['cast://false', 'cast://temp'], ['cast://temp', 'cast://false'], ['cast://false', 'cast://false/2'], ['memory'], ['temp-data'], ['file'], ['data']] as $kinds) {
    $cases[] = [$kinds, 'buffered first'];
}
$cases[] = [['cast://false', 'cast://temp'], 'buffered all'];
$cases[] = [['cast://temp', 'cast://false'], 'buffered last'];
$cases[] = [['cast://temp', 'cast://throws'], 'buffered last'];
$cases[] = [['cast://temp', 'closed'], 'buffered first'];
$cases[] = [['cast://self', 'temp'], 'buffered first'];

$recorded = [];
foreach ($cases as [$kinds, $state]) {
    $open = static fn (string $kind) => match (true) {
        str_starts_with($kind, 'cast://') => fopen($kind, 'r'),
        'nocast' === $kind => fopen('nocast://x', 'r'),
        'closed' === $kind => (static function () {
            $f = fopen('php://memory', 'r+');
            fclose($f);

            return $f;
        })(),
        'context' === $kind => stream_context_create(),
        default => Cast::open($kind),
    };
    Cast::$events = Cast::$kept = [];
    Cast::$streams = $streams = array_map($open, $kinds);
    foreach ($streams as $i => $stream) {
        if ('buffered all' === $state || ('buffered first' === $state && 0 === $i) || ('buffered last' === $state && $i === count($streams) - 1)) {
            'nocast' === $kinds[$i] ? @fread($stream, 1) : fread($stream, 1);
        }
    }
    set_error_handler(static function (int $type, string $message) {
        Cast::$events[] = ['error', $type, $message];

        return true;
    });
    $read = $streams;
    $write = $except = null;
    try {
        $answer = ['result', stream_select($read, $write, $except, 0, 0)];
    } catch (Throwable $e) {
        $answer = ['thrown', $e::class, $e->getMessage(), $e->getCode()];
    }
    restore_error_handler();
    $recorded[] = ['streams' => $kinds, 'state' => $state, 'events' => Cast::$events, 'answer' => $answer, 'left' => array_keys($read)];
}

echo json_encode(['php' => \PHP_VERSION, 'cases' => $recorded], \JSON_UNESCAPED_SLASHES), "\n";
