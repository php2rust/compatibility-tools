<?php
// foreach over a \Traversable object, one step at a time: the order of
// the Iterator method calls and of the loop body, with and without the
// key, with an early break, with an exception thrown by each method, and
// through IteratorAggregate (nested, and a getIterator() that throws).
// Each case lists the calls; "body K=>V" is the loop body, "caught C: M"
// the exception that ended the loop.

final class LogIterator implements Iterator
{
    private int $position = 0;

    public function __construct(
        private array $items,
        private array &$log,
        private ?string $throwIn = null,
        private int $throwAt = 0,
    ) {
    }

    private function call(string $method): void
    {
        $this->log[] = $method.' '.$this->position;
        if ($this->throwIn === $method && $this->throwAt === $this->position) {
            throw new RuntimeException($method.' failed at '.$this->position);
        }
    }

    public function rewind(): void
    {
        $this->position = 0;
        $this->call('rewind');
    }

    public function valid(): bool
    {
        $this->call('valid');

        return $this->position < count($this->items);
    }

    public function current(): mixed
    {
        $this->call('current');

        return array_values($this->items)[$this->position];
    }

    public function key(): mixed
    {
        $this->call('key');

        return array_keys($this->items)[$this->position];
    }

    public function next(): void
    {
        $this->call('next');
        ++$this->position;
    }
}

final class LogAggregate implements IteratorAggregate
{
    public function __construct(private Traversable $inner, private array &$log, private bool $throws = false)
    {
    }

    public function getIterator(): Traversable
    {
        $this->log[] = 'getIterator';
        if ($this->throws) {
            throw new LogicException('getIterator failed');
        }

        return $this->inner;
    }
}

$items = ['a' => 'x', 'b' => 'y', 'c' => 'z'];
$cases = [];

// [name, with key, break after N bodies (or null), throw in, throw at, aggregate depth, getIterator throws]
$scenarios = [
    ['keys', true, null, null, 0, 0, false],
    ['values', false, null, null, 0, 0, false],
    ['break', true, 1, null, 0, 0, false],
    ['break_values', false, 2, null, 0, 0, false],
    ['rewind_throws', true, null, 'rewind', 0, 0, false],
    ['valid_throws', true, null, 'valid', 1, 0, false],
    ['current_throws', true, null, 'current', 1, 0, false],
    ['key_throws', true, null, 'key', 2, 0, false],
    ['next_throws', true, null, 'next', 0, 0, false],
    ['aggregate', true, null, null, 0, 1, false],
    ['nested_aggregate', false, null, null, 0, 2, false],
    ['aggregate_throws', true, null, null, 0, 1, true],
];
foreach ($scenarios as [$name, $withKey, $breakAfter, $throwIn, $throwAt, $depth, $aggregateThrows]) {
    $log = [];
    $traversable = new LogIterator($items, $log, $throwIn, $throwAt);
    for ($i = 0; $i < $depth; ++$i) {
        $traversable = new LogAggregate($traversable, $log, $aggregateThrows && $i === $depth - 1);
    }
    $bodies = 0;
    try {
        if ($withKey) {
            foreach ($traversable as $k => $v) {
                $log[] = "body $k=>$v";
                if (++$bodies === $breakAfter) {
                    break;
                }
            }
        } else {
            foreach ($traversable as $v) {
                $log[] = "body $v";
                if (++$bodies === $breakAfter) {
                    break;
                }
            }
        }
    } catch (Exception $e) {
        $log[] = 'caught '.get_class($e).': '.$e->getMessage();
    }
    $cases[] = ['name' => $name, 'with_key' => $withKey, 'break_after' => $breakAfter, 'throw_in' => $throwIn, 'throw_at' => $throwAt, 'depth' => $depth, 'aggregate_throws' => $aggregateThrows, 'log' => $log];
}

// An infinite generator: the loop stops after 3 values and nothing past
// them is computed.
$computed = [];
$naturals = (function () use (&$computed) {
    for ($i = 0; ; ++$i) {
        $computed[] = $i;
        yield $i;
    }
})();
$seen = [];
foreach ($naturals as $n) {
    $seen[] = $n;
    if (count($seen) === 3) {
        break;
    }
}
$cases[] = ['name' => 'infinite_generator', 'seen' => $seen, 'computed' => $computed];

// A generator traversed a second time: after the loop broke on its first
// value (never advanced), on its second value, and after it finished.
foreach ([1, 2, null] as $firstBreak) {
    $generator = (function () {
        yield 'a' => 1;
        yield 'b' => 2;
    })();
    $runs = [];
    foreach ([$firstBreak, null] as $breakAfter) {
        $run = [];
        try {
            foreach ($generator as $k => $v) {
                $run[] = "$k=>$v";
                if (count($run) === $breakAfter) {
                    break;
                }
            }
        } catch (Exception $e) {
            $run[] = 'caught '.get_class($e).': '.$e->getMessage();
        }
        $runs[] = $run;
    }
    $cases[] = ['name' => 'generator_again', 'first_break' => $firstBreak, 'runs' => $runs];
}

echo json_encode($cases, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
