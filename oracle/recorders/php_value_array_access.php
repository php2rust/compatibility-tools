<?php
// ArrayObject and ArrayIterator offsets for
// crates/php2rs-compatibility-tools/tests/value/data/array_access.json (scripts/record.sh
// value-array-access): for each class and key of one array with null,
// false, 0 and "" entries, the method `offsetExists($key)`, `isset($o[$key])`
// and `offsetGet($key)` (null for a missing key, without its warning).
// Values are typed as lib/typed.php does.

error_reporting(E_ALL & ~E_WARNING);

require __DIR__ . '/lib/typed.php';

$array = ['foo' => null, 'bar' => 0, 'baz' => '', 1 => false, 'x' => 'v', 2 => [null]];
$keys = ['foo', 'bar', 'baz', 1, '1', 'x', 2, 'missing', 3, true];
$out = ['array' => typed_value($array), 'cases' => []];
foreach ([ArrayObject::class, ArrayIterator::class] as $class) {
    $object = new $class($array);
    foreach ($keys as $key) {
        $out['cases'][] = [
            'class' => $class,
            'key' => typed_value($key),
            'offsetExists' => $object->offsetExists($key),
            'isset' => isset($object[$key]),
            'offsetGet' => typed_value(@$object->offsetGet($key)),
        ];
    }
}
echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
