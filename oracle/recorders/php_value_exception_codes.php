<?php
// The class and getCode() of exceptions, for
// crates/php2rs-compatibility-tools/tests/value/data/exception_codes.json
// (scripts/record.sh value-exception-codes). A PDOException keeps the text of
// an SQLSTATE in its property $code.

$database = new PDO('sqlite::memory:');
$database->exec('CREATE TABLE item (id INTEGER PRIMARY KEY)');
$database->exec('INSERT INTO item VALUES (1)');
$calls = [
    static fn () => $database->exec('INSERT INTO item VALUES (1)'),
    static fn () => $database->exec('SELECT * FROM missing'),
    static fn () => new PDO('sqlite:/missing/file'),
    static fn () => throw new RuntimeException('', 12),
    static fn () => throw new LogicException(),
];
$codes = [];
foreach ($calls as $call) {
    try {
        $call();
    } catch (Exception $e) {
        $codes[] = [$e::class, $e->getCode()];
    }
}
echo json_encode($codes, JSON_THROW_ON_ERROR), "\n";
