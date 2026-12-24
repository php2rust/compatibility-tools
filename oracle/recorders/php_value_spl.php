<?php
// What the SPL classes php2rs_compatibility_tools::value's spl.rs (and the flags of its
// ArrayObject and ArrayIterator) copy answer, for
// crates/php2rs-compatibility-tools/tests/value/data/spl.json (scripts/record.sh value-spl):
//
// (Maps keep their keys in sorted order, as serde_json reads them.)
// - array_object: for each flags value, getFlags(), (array) $o,
//   getIteratorClass(), __serialize(), getArrayCopy();
// - array_iterator: the same for ArrayIterator (no getIteratorClass());
// - dllist: for each iterator mode and values, getIteratorMode(), the
//   pairs foreach gives, then count() after it (IT_MODE_DELETE empties it);
// - object_storage: objects (by their position in a list) attached with
//   infos, count(), the pairs foreach gives (key, object position, info),
//   __serialize() (objects by position);
// - weak_map: offsetSet() of objects, count(), foreach pairs, count()
//   after one object is gone.

function pairs(iterable $it, ?array $objects = null): array
{
    $out = [];
    foreach ($it as $k => $v) {
        $out[] = [$k, $v];
    }

    return $out;
}

$out = ['array_object' => [], 'array_iterator' => [], 'dllist' => [], 'object_storage' => [], 'weak_map' => []];

foreach ([0, ArrayObject::STD_PROP_LIST, ArrayObject::ARRAY_AS_PROPS, 3] as $flags) {
    $o = new ArrayObject([2, 'a' => 1], $flags);
    $out['array_object'][] = ['flags' => $flags, 'getFlags' => $o->getFlags(), 'array' => (array) $o, 'iteratorClass' => $o->getIteratorClass(), 'serialize' => $o->__serialize(), 'copy' => $o->getArrayCopy()];
    $o->setFlags(0);
    $out['array_object'][] = ['flags' => $flags, 'set' => 0, 'getFlags' => $o->getFlags(), 'array' => (array) $o];
    $i = new ArrayIterator([2, 'a' => 1], $flags);
    $out['array_iterator'][] = ['flags' => $flags, 'getFlags' => $i->getFlags(), 'array' => (array) $i, 'serialize' => $i->__serialize(), 'copy' => $i->getArrayCopy()];
}

foreach ([0, 2, 1, 3] as $mode) {
    foreach ([[], [1], [1, 'b', 3]] as $values) {
        $l = new SplDoublyLinkedList();
        foreach ($values as $v) {
            $l->push($v);
        }
        $l->setIteratorMode($mode);
        $out['dllist'][] = ['mode' => $mode, 'values' => $values, 'getIteratorMode' => $l->getIteratorMode(), 'pairs' => pairs($l), 'count' => count($l)];
    }
}

$objects = [new stdClass(), new stdClass(), new stdClass()];
foreach ([[], [[0, null]], [[0, 'x'], [1, 2], [0, 'y'], [2, [1]]]] as $attach) {
    $s = new SplObjectStorage();
    foreach ($attach as [$o, $info]) {
        $s[$objects[$o]] = $info;
    }
    $got = [];
    foreach ($s as $k => $obj) {
        $got[] = [$k, array_search($obj, $objects, true), $s->getInfo()];
    }
    $s->rewind();
    [$flat, $members] = $s->__serialize();
    $serialized = [];
    foreach ($flat as $i => $item) {
        $serialized[] = 0 === $i % 2 ? array_search($item, $objects, true) : $item;
    }
    $out['object_storage'][] = ['attach' => $attach, 'count' => count($s), 'pairs' => $got, 'current' => $s->valid() ? array_search($s->current(), $objects, true) : null, 'serialize' => [$serialized, $members]];
}

$w = new WeakMap();
$a = new stdClass();
$b = new stdClass();
$w[$a] = 123;
$w[$b] = 'b';
$w[$a] = 124;
$got = [];
foreach ($w as $k => $v) {
    $got[] = [$k === $a ? 'a' : 'b', $v];
}
$before = count($w);
unset($k, $v, $b);
$out['weak_map'] = ['count' => $before, 'pairs' => $got, 'count_after_unset' => count($w)];

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
