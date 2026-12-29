<?php
// var_dump() of scalars, arrays and objects, for
// crates/php2rs-compatibility-tools/tests/value/data/var_dump.json (scripts/record.sh
// value-var-dump): each case is the typed arguments and the printed text.

ini_set('display_errors', 'stderr');
require __DIR__.'/lib/typed.php';

$values = [
    null, true, false, 0, 1, -1, PHP_INT_MAX, PHP_INT_MIN,
    0.0, -0.0, 1.0, -1.5, 0.1, 0.3 - 0.2, 1e15, 1e16, 1e20, 1e21, 1e25, 1.5e-5, 1e-4, 0.0001234, 123456789012345.678,
    INF, -INF, NAN, M_PI,
    '', 'foo', "a\"b", "multi\nline", "\0\xff", 'été',
    [], [1, 2, 3], ['foo' => 'foo', 'bar' => 'bar'], [5 => 'a', 'k' => [1, ['x' => null]], -3 => true],
    [[]], ['a' => [], 'b' => [[[1.5]]]], ['"quoted"' => 1, '' => 2, '12' => 3, '012' => 4],
];

function dump(mixed ...$args): string
{
    ob_start();
    var_dump(...$args);

    return ob_get_clean();
}

$cases = [];
foreach ($values as $v) {
    $cases[] = ['args' => [typed_value($v)], 'out' => base64_encode(dump($v))];
}
$cases[] = ['args' => [typed_value('foo'), typed_value('bar')], 'out' => base64_encode(dump('foo', 'bar'))];
$cases[] = ['args' => [typed_value(1), typed_value([2]), typed_value(null)], 'out' => base64_encode(dump(1, [2], null))];

// Objects, which the test builds itself. The number of an object (`#3`) is
// not compared, only which numbers are the same.
enum Suit: string
{
    case Hearts = 'H';
}
class Hidden
{
    private $a = 1;
    protected $b = [2];
    public $c;
}
class HiddenChild extends Hidden
{
    private $a = 'q';
}
class WithDebugInfo
{
    private $x = 1;

    public function __debugInfo()
    {
        return ['z' => 1, "\0WithDebugInfo\0p" => 2, "\0*\0q" => 3, 5 => 6];
    }
}
$one = new stdClass();
$one->n = 1;
$loop = new stdClass();
$loop->self = $loop;
$loop->list = [$loop, $one, $one];
$storage = new SplObjectStorage();
$storage[$one] = 'data';
$list = new SplDoublyLinkedList();
$list[] = 1;
$list[] = 'b';
$map = new WeakMap();
$map[$one] = 5;
$objects = [
    'one' => $one,
    'empty' => new stdClass(),
    'nested' => [$one, new stdClass(), 'k' => [$one]],
    'number names' => (object) [1, 'a' => []],
    'enum' => [Suit::Hearts],
    'hidden' => new Hidden(),
    'hidden child' => new HiddenChild(),
    'debug info' => [new WithDebugInfo()],
    'loop' => $loop,
    'storage' => $storage,
    'list' => $list,
    'map' => $map,
    'array object' => new ArrayObject(['k' => 1]),
    'array iterator' => new ArrayIterator([1]),
    'date' => new DateTimeImmutable('2024-01-02 03:04:05.678 Europe/Paris'),
    'interval' => new DateInterval('P1DT2H'),
    'hash' => hash_init('md5'),
    'incomplete' => unserialize('O:3:"Foo":1:{s:1:"a";i:1;}'),
];

echo json_encode(['cases' => $cases, 'objects' => array_map(static fn ($v) => base64_encode(dump($v)), $objects)], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
