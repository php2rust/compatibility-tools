<?php
// serialize() of values that hold one object more than once, for
// crates/php2rs-compatibility-tools/tests/value/data/serialize_refs.json (scripts/record.sh
// value-serialize-refs): each case by name, and serialize()'s output in
// base64. The Rust test builds the same values. "reread" is
// serialize(unserialize(...)) of that output: an `r:N;` back-reference takes
// a slot when it is read, as when it is written. "incomplete" is
// serialize(unserialize($data)) of objects whose class does not exist.

ini_set('display_errors', 'stderr');

enum Suit
{
    case Hearts;
    case Spades;
}

final class Point
{
    public function __construct(public mixed $x = null, public mixed $y = null)
    {
    }
}

final class Legacy implements Serializable
{
    public function __construct(private string $value = '')
    {
    }

    public function serialize(): string
    {
        return $this->value;
    }

    public function unserialize($data): void
    {
        $this->value = $data;
    }
}

final class Magic
{
    public function __construct(private array $data = [])
    {
    }

    public function __serialize(): array
    {
        return $this->data;
    }

    public function __unserialize(array $data): void
    {
        $this->data = $data;
    }
}

function obj(array $properties): stdClass
{
    return (object) $properties;
}

$cases = [];

$o = obj(['a' => 1]);
$cases['list_twice'] = [$o, $o];

$o = obj(['a' => 1]);
$cases['property_twice'] = obj(['x' => $o, 'y' => $o]);

$o = obj([]);
$cases['after_scalars_and_arrays'] = [1, [2, [3, 'x']], 'k' => $o, null, ['in' => $o], 2.5, $o];

$cases['distinct_equal_objects'] = [obj(['a' => 1]), obj(['a' => 1])];

$a = ['x' => 1];
$cases['array_twice'] = [$a, $a, obj([])];

$inner = obj(['v' => 'w']);
$outer = obj(['inner' => $inner]);
$cases['nested_object_then_outer'] = [$outer, $inner, $outer];

$cases['enum_twice'] = [Suit::Hearts, Suit::Hearts, Suit::Spades, obj([])];

$p = new Point(obj([]), null);
$cases['declared_class'] = [$p, $p->x, $p];

$o = obj(['n' => 1]);
$cases['top_level_object'] = obj(['first' => $o, 'list' => [$o, [$o]]]);

$o = obj(['o' => 1]);
$p = obj(['p' => 2]);
$cases['back_reference_takes_a_slot'] = [$o, $o, $p, $p];

$l = new Legacy('15.98');
$cases['serializable_twice'] = [obj(['v' => $l]), $l, new Legacy('')];

// __serialize(): the array is written with its keys as they are (an
// integer key stays `i:N;`, unlike a property name), objects in it counted
$o = obj(['m' => 1]);
$cases['magic_serialize'] = [new Magic(['x', 'k' => $o, 5 => true, '7' => [$o]]), $o, new Magic([])];

$out = [];
foreach ($cases as $name => $value) {
    $serialized = serialize($value);
    $out[] = [
        'name' => $name,
        'serialized' => base64_encode($serialized),
        'reread' => base64_encode(serialize(unserialize($serialized))),
    ];
}

// An object of a class that does not exist is written with the class name it
// was read with, not as __PHP_Incomplete_Class
$incomplete = [];
foreach ([
    'O:3:"Foo":0:{}',
    'O:3:"Foo":2:{s:1:"a";i:1;s:4:"'."\0*\0".'b";O:3:"Bar":0:{}}',
    'a:3:{i:0;O:3:"Foo":1:{s:1:"a";i:1;}i:1;r:2;i:2;O:8:"stdClass":0:{}}',
    'O:22:"__PHP_Incomplete_Class":2:{s:1:"z";i:1;s:27:"__PHP_Incomplete_Class_Name";s:3:"Baz";}',
] as $data) {
    $incomplete[] = [
        'data' => base64_encode($data),
        'serialized' => base64_encode(serialize(unserialize($data))),
    ];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out, 'incomplete' => $incomplete], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
