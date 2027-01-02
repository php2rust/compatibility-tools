<?php
// Calls of the methods of ArrayIterator and ArrayObject by name, in order on
// one object, for
// crates/php2rs-compatibility-tools/tests/value/data/array_iterator.json
// (scripts/record.sh value-array-iterator): what each call gives or throws,
// and the array at the end. Values are typed as lib/typed.php does.

error_reporting(E_ALL & ~E_WARNING & ~E_DEPRECATED);

require __DIR__ . '/lib/typed.php';

$array = ['a' => 1, 'b' => null, 5 => 'five', 'c' => [3]];
$step = [['valid'], ['key'], ['current'], ['next']];
$all = [
    'a loop' => [ArrayIterator::class, [...$step, ...$step, ...$step, ...$step, ...$step, ['rewind'], ...$step]],
    'seek' => [ArrayIterator::class, [['seek', 2], ['key'], ['current'], ['seek', 4], ['key'], ['seek', -1], ['key'], ['seek', 0], ['key']]],
    'unset the current entry' => [ArrayIterator::class, [['next'], ['offsetUnset', 'b'], ['valid'], ['key'], ['next'], ['key'], ['count']]],
    'unset an earlier entry' => [ArrayIterator::class, [['next'], ['next'], ['offsetUnset', 'a'], ['key'], ['next'], ['key']]],
    'unset a later entry' => [ArrayIterator::class, [['next'], ['offsetUnset', 5], ['key'], ['next'], ['key']]],
    'unset the last entry' => [ArrayIterator::class, [['seek', 3], ['offsetUnset', 'c'], ['valid'], ['key'], ['current'], ['rewind'], ['key']]],
    'change the current entry' => [ArrayIterator::class, [['offsetSet', 'a', 'new'], ['current'], ['offsetSet', null, 'last'], ['offsetGet', 6], ['count']]],
    'append at the end' => [ArrayIterator::class, [['seek', 3], ['append', 'x'], ['next'], ['key'], ['current'], ['next'], ['valid']]],
    'an object' => [ArrayObject::class, [['offsetSet', 'a', 2], ['offsetGet', 'a'], ['offsetUnset', 'b'], ['append', 'x'], ['offsetExists', 6], ['count'], ['getArrayCopy']]],
    'exchange the array' => [ArrayObject::class, [['exchangeArray', ['z' => 26]], ['count'], ['getArrayCopy']]],
];
$out = [];
foreach ($all as $name => [$class, $calls]) {
    $object = new $class($array);
    $results = [];
    foreach ($calls as $call) {
        $arguments = array_slice($call, 1);
        try {
            $result = ['returns' => typed_value($object->{$call[0]}(...$arguments))];
        } catch (Exception $thrown) {
            $result = ['throws' => [$thrown::class, $thrown->getMessage()]];
        }
        $results[] = ['method' => $call[0], 'arguments' => array_map(typed_value(...), $arguments)] + $result;
    }
    $out[] = ['name' => $name, 'class' => $class, 'calls' => $results, 'copy' => typed_value($object->getArrayCopy())];
}
echo json_encode(['array' => typed_value($array), 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
