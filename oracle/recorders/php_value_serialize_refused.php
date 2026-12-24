<?php
// serialize() of objects of the built-in classes that refuse it, for
// crates/php2rs-compatibility-tools/tests/value/data/serialize_refused.json
// (scripts/record.sh value-serialize-refused): each case by name, and what
// serialize() threw (class and message), or its output in base64. The Rust
// test builds stand-ins of the same classes.

ini_set('display_errors', 'stderr');

class MyFileInfo extends SplFileInfo
{
}

class PlainDocument extends DOMDocument
{
}

class SerializedDocument extends DOMDocument
{
    public function __serialize(): array
    {
        return ['v' => 1];
    }

    public function __unserialize(array $data): void
    {
    }
}

class Holder
{
    public function __serialize(): array
    {
        return ['file' => new SplFileInfo(__FILE__)];
    }

    public function __unserialize(array $data): void
    {
    }
}

class User
{
    public function __construct(public string $name = 'u', public mixed $file = null)
    {
    }
}

$cases = [
    'closure' => function () {},
    'generator' => (function () { yield 1; })(),
    'weak_map' => new WeakMap(),
    'weak_reference' => WeakReference::create(new stdClass()),
    'fiber' => new Fiber(function () {}),
    'spl_file_info' => new SplFileInfo(__FILE__),
    'spl_file_info_subclass' => new MyFileInfo(__FILE__),
    'spl_file_object' => new SplFileObject(__FILE__),
    'spl_temp_file_object' => new SplTempFileObject(),
    'directory_iterator' => new DirectoryIterator(__DIR__),
    'reflection_class' => new ReflectionClass('stdClass'),
    'simple_xml_element' => new SimpleXMLElement('<a/>'),
    'pdo' => new PDO('sqlite::memory:'),
    'dom_document' => new DOMDocument(),
    'dom_subclass' => new PlainDocument(),
    'dom_subclass_with_methods' => new SerializedDocument(),
    'xpath' => new DOMXPath(new DOMDocument()),
    'in_a_property' => new User('u', new SplFileInfo(__FILE__)),
    'in_an_array' => ['ok', ['f' => new SplFileInfo(__FILE__)]],
    'in_magic_serialize' => new Holder(),
    'serializable' => new User('u', 'f'),
];

$out = [];
foreach ($cases as $name => $value) {
    try {
        $out[] = ['name' => $name, 'serialized' => base64_encode(serialize($value))];
    } catch (Throwable $e) {
        $out[] = ['name' => $name, 'thrown' => [get_class($e), $e->getMessage()]];
    }
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
