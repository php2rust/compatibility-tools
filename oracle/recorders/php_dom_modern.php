<?php
// PHP 8.4.27 / libxml vectors for the subset of the PHP 8.4 \Dom API that
// symfony/ux-icons' IconFactory calls: \Dom\XMLDocument::createFromString()
// with LIBXML_NOBLANKS (and without), the tree it builds, getAttribute(),
// getElementsByTagName(), removeChild(), removeAttributeNode(), and
// \Dom\HTMLDocument::saveHtml() of a node imported into an empty HTML
// document (HTML5 serialization).
//
// Each case: the input (`xml`, or `b64` for bytes that are not UTF-8), the
// options, and either the error PHP throws or the tree, the attribute
// reads, the element lists, the HTML of the document element, and the HTML
// after removing nodes and attributes as IconFactory does.

const SVG = 'http://www.w3.org/2000/svg';
const XLINK = 'http://www.w3.org/1999/xlink';
const XHTML = 'http://www.w3.org/1999/xhtml';
const MATHML = 'http://www.w3.org/1998/Math/MathML';

function node_dump(\Dom\Node $n): array
{
    $attrs = [];
    if ($n instanceof \Dom\Element) {
        foreach ($n->attributes as $a) {
            $attrs[] = [$a->nodeName, $a->localName, $a->prefix, $a->namespaceURI, $a->value];
        }
    }
    $children = [];
    // The declarations of a document type are not nodes of the port, and a
    // reference's child is the entity's declaration.
    $leaf = $n instanceof \Dom\EntityReference || $n instanceof \Dom\DocumentType;
    foreach ($leaf ? [] : $n->childNodes as $c) {
        $children[] = node_dump($c);
    }
    return [
        $n->nodeType,
        $n->nodeName,
        $n instanceof \Dom\Element ? $n->localName : null,
        $n instanceof \Dom\Element ? $n->prefix : null,
        $n instanceof \Dom\Element ? $n->namespaceURI : null,
        $n instanceof \Dom\CharacterData || $n instanceof \Dom\ProcessingInstruction ? $n->data : null,
        $attrs,
        $children,
    ];
}

// IconFactory::sanitizeElement() with a fixed rule: drop CDATA sections,
// processing instructions, elements named script or x (any case), and
// attributes whose name starts with "on" (any case).
function strip(\Dom\Element $element): void
{
    $dangerous = [];
    foreach ($element->attributes as $attribute) {
        if (str_starts_with(strtolower($attribute->nodeName), 'on')) {
            $dangerous[] = $attribute;
        }
    }
    foreach ($dangerous as $attribute) {
        $element->removeAttributeNode($attribute);
    }
    $children = [];
    $raw = [];
    foreach ($element->childNodes as $child) {
        if ($child instanceof \Dom\Element) {
            $children[] = $child;
        } elseif ($child instanceof \Dom\CDATASection || $child instanceof \Dom\ProcessingInstruction) {
            $raw[] = $child;
        }
    }
    foreach ($raw as $child) {
        $element->removeChild($child);
    }
    foreach ($children as $child) {
        if (in_array(strtolower($child->localName), ['script', 'x'], true)) {
            $element->removeChild($child);
            continue;
        }
        strip($child);
    }
}

// IconFactory::replaceEntityReferences() for the attributes: a value is
// serialized with its references until it is assigned.
function replace_references(\Dom\Element $element): void
{
    foreach ($element->attributes as $attribute) {
        foreach ($attribute->childNodes as $child) {
            if ($child instanceof \Dom\EntityReference) {
                $attribute->value = $attribute->value;
                break;
            }
        }
    }
    foreach ($element->childNodes as $child) {
        if ($child instanceof \Dom\Element) {
            replace_references($child);
        }
    }
}

function html_of(\Dom\Element $element): array
{
    $html = \Dom\HTMLDocument::createEmpty();
    $imported = $html->importNode($element, true);
    $children = [];
    foreach ($imported->childNodes as $child) {
        $children[] = $html->saveHtml($child);
    }
    return [$html->saveHtml($imported), $children];
}

function record(string $xml, bool $noBlanks): array
{
    $options = \LIBXML_NONET | \LIBXML_NOERROR | ($noBlanks ? \LIBXML_NOBLANKS : 0);
    try {
        $document = \Dom\XMLDocument::createFromString($xml, $options);
    } catch (\Throwable $e) {
        return ['error' => [get_class($e), $e->getMessage()]];
    }
    $root = $document->documentElement;
    $out = ['tree' => node_dump($document)];
    if (null === $root) {
        return $out;
    }
    $reads = [];
    foreach (['xmlns', 'xmlns:xlink', 'id', 'viewBox', 'xlink:href', 'missing'] as $name) {
        $reads[$name] = $root->getAttribute($name);
    }
    $out['get_attribute'] = $reads;
    $lists = [];
    foreach (['svg', 'g', 's:svg', '*'] as $name) {
        $found = [];
        foreach ($document->getElementsByTagName($name) as $e) {
            $found[] = $e->nodeName;
        }
        $lists[$name] = $found;
    }
    $out['elements'] = $lists;
    // A reference's own text content is null; its parent's has the entity's
    // text, which the port does not keep.
    if (!str_contains($xml, '<!ENTITY')) {
        $out['text_content'] = $root->textContent;
    }
    replace_references($root);
    [$out['html'], $out['html_children']] = html_of($root);
    strip($root);
    [$out['stripped'], ] = html_of($root);
    return $out;
}

$svg = 'xmlns="' . SVG . '"';
$inputs = [
    // IconFactory's own shapes.
    "<svg $svg viewBox=\"0 0 24 24\" fill=\"currentColor\"><path d=\"M0 0h24v24H0z\"/></svg>",
    "<svg viewBox=\"0 0 24 24\" $svg xmlns:xlink=\"" . XLINK . "\" id=\"i\">\n  <defs>\n    <path id=\"a\" d=\"M1 1\"/>\n  </defs>\n  <use xlink:href=\"#a\"/>\n</svg>\n",
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- generator -->\n<svg $svg><g fill=\"none\"><circle cx=\"1\" cy=\"1\" r=\"1\"/></g></svg>",
    "<svg $svg xmlns:xlink=\"" . XLINK . "\"><path d=\"x\" onclick=\"a()\" ONLOAD=\"b\"/><script>alert(1)</script><a xlink:href=\"javascript:x\" onmouseover=\"y\"><text>t</text></a></svg>",
    "<svg $svg><g><![CDATA[<img onerror=x>]]></g><?pi data?><style>.a{fill:red}</style><style><![CDATA[</style><script>]]></style></svg>",
    "<svg $svg>\n\t<title>Icon</title>\n\t<desc>A &amp; B &lt;c&gt;</desc>\n</svg>",
    "<svg $svg><svg $svg/></svg>",
    "<s:svg xmlns:s=\"" . SVG . "\"><s:path d=\"1\"/></s:svg>",
    // Blank text with LIBXML_NOBLANKS.
    "<svg $svg><a>  </a><b>x  <c/>  <d/></b><e>  <f/>  </e><g><!--c-->  <h/></g><i><![CDATA[x]]>  <j/></i><k xml:space=\"preserve\">  <l/></k></svg>",
    "<svg><a>&amp;  <b/></a><c>&#32;<d/></c><e> &#x20; <f/></e><g>\r\n\t<h/>\r\n</g></svg>",
    '<svg><g>' . str_repeat(' ', 400) . '<h/>' . str_repeat("\n", 350) . '</g><i>' . str_repeat(' ', 310) . '</i></svg>',
    "<svg xml:space=\"preserve\"><a>  <b/>  </a><c xml:space=\"default\">  <d/>  </c></svg>",
    "<svg><a> <!--c--> <b/> <?p?> </a><c> <![CDATA[ ]]> <d/></c><e>\n<f/>t<g/>\n</e></svg>",
    "<svg> \n <a/> \n </svg>",
    // HTML5 serialization.
    "<svg $svg><text a=\"&lt;&gt;&amp;&quot;&apos;&#160;\u{e9}&#9;&#10;\">&lt;&gt;&amp;\"'&#160;\u{e9}</text></svg>",
    "<svg $svg xmlns:xlink=\"" . XLINK . "\" xmlns:foo=\"urn:f\"><use xlink:href=\"#a\" xml:lang=\"en\" foo:bar=\"1\" xmlns:q=\"urn:q\" q:z=\"2\"/><foo:el foo:x=\"1\"><br/><img/></foo:el><br/><style>a&lt;b{}</style><script>x&lt;y</script></svg>",
    "<svg $svg xmlns:xl=\"" . XLINK . "\" xmlns:x=\"http://www.w3.org/XML/1998/namespace\"><use xl:href=\"#a\" x:lang=\"en\"/></svg>",
    "<svg $svg><g><![CDATA[<i>&]]></g><g><?pi data?></g><g><!--c--></g><g><!----></g><g><?empty?></g></svg>",
    "<svg $svg><foreignObject><div xmlns=\"" . XHTML . "\"><br/><img src=\"a\"/><style>a&lt;b<![CDATA[&]]></style><p>x</p><template>t<b/></template></div></foreignObject></svg>",
    "<div xmlns=\"" . XHTML . "\"><noscript>a&lt;</noscript><xmp>a&lt;</xmp><iframe>a&lt;</iframe><noembed>a&lt;</noembed><noframes>a&lt;</noframes><plaintext>a&lt;</plaintext><style><b>x</b>&amp;</style><textarea>a&lt;</textarea><pre>\nx</pre><listing>\ny</listing><basefont/><frame/><keygen/><param/><wbr/><hr/><area/><base/><col/><embed/><input/><link/><meta/><source/><track/><bgsound/><br>x</br><h:p xmlns:h=\"" . XHTML . "\"/></div>",
    '<svg><path d="1"/><Path/><SVG/></svg>',
    '<svg xmlns="' . MATHML . '"><mi xmlns:m="' . MATHML . '"><m:mo/></mi></svg>',
    "<svg $svg><g xmlns=\"\"><h/></g><s:svg xmlns:s=\"" . SVG . "\"/></svg>",
    "<svg $svg><g><svg/></g><s:svg xmlns:s=\"" . SVG . "\"/><SVG/><svg xmlns=\"\"/></svg>",
    '<svg xmlns:a="urn:a" a:b="1" b="2" xmlns:a2="urn:a" a2:b="3"/>',
    '<a:svg/>',
    '<svg a:b="1"/>',
    "<svg $svg><t>\u{1F600}\u{a0}\u{2028}</t><t a=\"\u{a0}&#xA0;\"/></svg>",
    '<svg><t a="&#13;&#10;&#9;x" b="  y  z  "/></svg>',
    "<svg><style>a<![CDATA[</style>]]><!--c--><?p d?><b>c</b></style></svg>",
    "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg $svg><g/></svg>",
    '<!DOCTYPE svg><svg/>',
    // Declarations of the internal subset.
    '<!DOCTYPE svg [<!ENTITY c ":"><!ENTITY t "text"><!ENTITY e "<b>x</b>"><!ENTITY n "a&c;b">]><svg id="a&c;b" d="&n;">x&t;y<g id="q&c;r">&e;</g> <g> &t; </g> </svg>',
    '<!DOCTYPE svg [<!ENTITY colon ""><!ENTITY c ":">]><svg><a href="javascript&colon;x"><g/></a><a href="javascript&c;x" onclick="&c;"/></svg>',
    '<!DOCTYPE svg [<!ATTLIST svg z CDATA "def">]><svg> <g> <b/> </g> </svg>',
    '<!DOCTYPE svg [<!ENTITY e SYSTEM "e.txt">]><svg>a&e;</svg>',
    // Errors.
    '<svg',
    '',
    '<svg>&foo;</svg>',
    '<!DOCTYPE svg [<!ENTITY e "x">]><svg>&f;</svg>',
    '<a/><b/>',
    "<svg $svg xmlns=\"urn:x\"/>",
    '<svg a="1" a="2"/>',
    '<svg><g></svg>',
    'not xml',
    "<svg>\u{0}</svg>",
    "\u{feff}<svg/>",
];

$cases = [];
foreach ($inputs as $xml) {
    foreach ([true, false] as $noBlanks) {
        $cases[] = ['xml' => $xml, 'no_blanks' => $noBlanks] + record($xml, $noBlanks);
    }
}
foreach ([
    "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><svg a=\"\xe9\">\xe9</svg>",
    "<svg>\xff</svg>",
] as $bytes) {
    $cases[] = ['b64' => base64_encode($bytes), 'no_blanks' => true] + record($bytes, true);
}

echo json_encode(
    ['php' => PHP_VERSION, 'libxml' => LIBXML_DOTTED_VERSION, 'cases' => $cases],
    JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE,
), "\n";
