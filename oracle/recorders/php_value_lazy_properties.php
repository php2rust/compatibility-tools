<?php
// PHP 8.4.27 native lazy ghost property transitions.
class LazyFixture { public int $id; public string $name = 'default'; public ?string $other = null; }
$r = new ReflectionClass(LazyFixture::class);
$o = $r->newLazyGhost(static function ($object): void {});
$names = ['id', 'name', 'other'];
$out = [];
$snapshot = static function (string $step) use ($r, $o, $names, &$out): void {
    $lazy = [];
    foreach ($names as $name) { $lazy[] = $r->getProperty($name)->isLazy($o); }
    $out[] = [$step, $r->isUninitializedLazyObject($o), $lazy];
};
$snapshot('new');
$r->getProperty('id')->skipLazyInitialization($o);
$snapshot('skip-id');
$r->getProperty('id')->setRawValueWithoutLazyInitialization($o, 1);
$snapshot('write-id');
$r->getProperty('name')->setRawValueWithoutLazyInitialization($o, 'name');
$snapshot('write-name');
$r->getProperty('other')->setRawValueWithoutLazyInitialization($o, null);
$snapshot('write-other');
$o = $r->newLazyGhost(static function ($object): void {});
$lazy = []; foreach ($names as $name) { $lazy[] = $r->getProperty($name)->isLazy($o); }
$out[] = ['new-again', $r->isUninitializedLazyObject($o), $lazy];
$r->markLazyObjectAsInitialized($o);
$lazy = []; foreach ($names as $name) { $lazy[] = $r->getProperty($name)->isLazy($o); }
$out[] = ['mark-initialized', $r->isUninitializedLazyObject($o), $lazy];
class EmptyLazyFixture {}
$emptyClass = new ReflectionClass(EmptyLazyFixture::class);
$empty = $emptyClass->newLazyGhost(static function ($object): void {});
$out[] = ['empty', $emptyClass->isUninitializedLazyObject($empty), []];
echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
