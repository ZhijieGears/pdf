package ops

import (
	"bytes"
	"strconv"
)

// A content stream is a sequence of operands followed by an operator (ISO 32000-1 7.8.2); the lexer below reads
// the object syntax of 7.3 (numbers, strings, names, arrays, dictionaries) and skips inline image data (8.9.7).

type tokKind int

const (
	tokNumber tokKind = iota
	tokString
	tokName
	tokArray
	tokDict
	tokBool
	tokNull
	tokOp
)

type tok struct {
	kind tokKind
	num  float64
	str  []byte
	arr  []tok
	dict map[string]tok
}

func (t tok) name() string { return string(t.str) }

type lexer struct {
	b   []byte
	pos int
}

func isWhite(c byte) bool {
	return c == ' ' || c == '\n' || c == '\r' || c == '\t' || c == '\f' || c == 0
}

func isDelim(c byte) bool {
	return bytes.IndexByte([]byte("()<>[]{}/%"), c) >= 0
}

func (l *lexer) skipSpace() {
	for l.pos < len(l.b) {
		c := l.b[l.pos]
		if isWhite(c) {
			l.pos++
		} else if c == '%' {
			for l.pos < len(l.b) && l.b[l.pos] != '\n' && l.b[l.pos] != '\r' {
				l.pos++
			}
		} else {
			return
		}
	}
}

func (l *lexer) next(depth int) (tok, bool) {
	l.skipSpace()
	if l.pos >= len(l.b) {
		return tok{}, false
	}
	c := l.b[l.pos]
	switch {
	case c == '(':
		return tok{kind: tokString, str: l.literal()}, true
	case c == '<' && l.pos+1 < len(l.b) && l.b[l.pos+1] == '<':
		l.pos += 2
		d := map[string]tok{}
		for {
			l.skipSpace()
			if l.pos+1 < len(l.b) && l.b[l.pos] == '>' && l.b[l.pos+1] == '>' {
				l.pos += 2
				return tok{kind: tokDict, dict: d}, true
			}
			k, ok := l.next(depth + 1)
			if !ok || depth > 32 {
				return tok{kind: tokDict, dict: d}, true
			}
			v, ok := l.next(depth + 1)
			if !ok {
				return tok{kind: tokDict, dict: d}, true
			}
			if k.kind == tokName {
				d[k.name()] = v
			}
		}
	case c == '<':
		return tok{kind: tokString, str: l.hex()}, true
	case c == '/':
		l.pos++
		start := l.pos
		for l.pos < len(l.b) && !isWhite(l.b[l.pos]) && !isDelim(l.b[l.pos]) {
			l.pos++
		}
		return tok{kind: tokName, str: unescapeName(l.b[start:l.pos])}, true
	case c == '[':
		l.pos++
		var a []tok
		for {
			l.skipSpace()
			if l.pos >= len(l.b) {
				return tok{kind: tokArray, arr: a}, true
			}
			if l.b[l.pos] == ']' {
				l.pos++
				return tok{kind: tokArray, arr: a}, true
			}
			t, ok := l.next(depth + 1)
			if !ok || depth > 32 {
				return tok{kind: tokArray, arr: a}, true
			}
			a = append(a, t)
		}
	case c == ']' || c == '>' || c == ')' || c == '{' || c == '}':
		l.pos++
		return tok{kind: tokOp, str: []byte{c}}, true
	}
	start := l.pos
	for l.pos < len(l.b) && !isWhite(l.b[l.pos]) && !isDelim(l.b[l.pos]) {
		l.pos++
	}
	word := l.b[start:l.pos]
	if f, err := strconv.ParseFloat(string(word), 64); err == nil && (word[0] == '-' || word[0] == '+' || word[0] == '.' || (word[0] >= '0' && word[0] <= '9')) {
		return tok{kind: tokNumber, num: f}, true
	}
	if n, ok := looseNumber(word); ok {
		return tok{kind: tokNumber, num: n}, true
	}
	switch string(word) {
	case "true", "false":
		return tok{kind: tokBool, str: word}, true
	case "null":
		return tok{kind: tokNull}, true
	}
	return tok{kind: tokOp, str: word}, true
}

// looseNumber reads numbers such as "--5" or "5-" that writers produce and readers accept (pdf.js 4.0 lexer.js getNumber).
func looseNumber(w []byte) (float64, bool) {
	t := bytes.TrimLeft(w, "+-")
	t = bytes.TrimRight(t, "+-")
	if len(t) == 0 || len(t) == len(w) {
		return 0, false
	}
	f, err := strconv.ParseFloat(string(t), 64)
	if err != nil {
		return 0, false
	}
	if w[0] == '-' {
		f = -f
	}
	return f, true
}

func unescapeName(b []byte) []byte {
	if bytes.IndexByte(b, '#') < 0 {
		return b
	}
	out := make([]byte, 0, len(b))
	for i := 0; i < len(b); i++ {
		if b[i] == '#' && i+2 < len(b) {
			if v, err := strconv.ParseUint(string(b[i+1:i+3]), 16, 8); err == nil {
				out = append(out, byte(v))
				i += 2
				continue
			}
		}
		out = append(out, b[i])
	}
	return out
}

// literal reads a literal string with its escapes and balanced parentheses (ISO 32000-1 7.3.4.2).
func (l *lexer) literal() []byte {
	l.pos++
	var out []byte
	depth := 1
	for l.pos < len(l.b) {
		c := l.b[l.pos]
		l.pos++
		switch c {
		case '(':
			depth++
		case ')':
			depth--
			if depth == 0 {
				return out
			}
		case '\\':
			if l.pos >= len(l.b) {
				return out
			}
			e := l.b[l.pos]
			l.pos++
			switch e {
			case 'n':
				out = append(out, '\n')
			case 'r':
				out = append(out, '\r')
			case 't':
				out = append(out, '\t')
			case 'b':
				out = append(out, '\b')
			case 'f':
				out = append(out, '\f')
			case '\r':
				if l.pos < len(l.b) && l.b[l.pos] == '\n' {
					l.pos++
				}
			case '\n':
			default:
				if e >= '0' && e <= '7' {
					v := int(e - '0')
					for k := 0; k < 2 && l.pos < len(l.b) && l.b[l.pos] >= '0' && l.b[l.pos] <= '7'; k++ {
						v = v*8 + int(l.b[l.pos]-'0')
						l.pos++
					}
					out = append(out, byte(v)) //nolint:gosec // high-order overflow is ignored (ISO 32000-1 7.3.4.2)
				} else {
					out = append(out, e)
				}
			}
			continue
		}
		out = append(out, c)
	}
	return out
}

// hex reads a hexadecimal string; an odd last digit is followed by 0 (ISO 32000-1 7.3.4.3).
func (l *lexer) hex() []byte {
	l.pos++
	var out []byte
	hi, have := byte(0), false
	for l.pos < len(l.b) {
		c := l.b[l.pos]
		l.pos++
		if c == '>' {
			break
		}
		var v byte
		switch {
		case c >= '0' && c <= '9':
			v = c - '0'
		case c >= 'a' && c <= 'f':
			v = c - 'a' + 10
		case c >= 'A' && c <= 'F':
			v = c - 'A' + 10
		default:
			continue
		}
		if have {
			out = append(out, hi<<4|v)
			have = false
		} else {
			hi, have = v, true
		}
	}
	if have {
		out = append(out, hi<<4)
	}
	return out
}

// skipInlineImage moves past the data of an inline image, after its ID operator, to the EI operator: the end is
// EI between white space followed by white space or the end (ISO 32000-1 8.9.7; the data has no length).
func (l *lexer) skipInlineImage() {
	if l.pos < len(l.b) && isWhite(l.b[l.pos]) {
		l.pos++
	}
	for i := l.pos; i+1 < len(l.b); i++ {
		if l.b[i] == 'E' && l.b[i+1] == 'I' && (i == 0 || isWhite(l.b[i-1])) && (i+2 == len(l.b) || isWhite(l.b[i+2])) {
			l.pos = i + 2
			return
		}
	}
	l.pos = len(l.b)
}

// contentArgs caps the operands kept for one operator of a content stream, against hostile files; no operator of
// ISO 32000-1 annex A takes more than a few. A CMap's mapping blocks are operands of one operator, up to 100
// entries by Adobe Technical Note #5014 and more in files seen, so CMaps keep up to cmapArgs.
const contentArgs, cmapArgs = 64, 3 << 16

func eachOp(content []byte, f func(op string, args []tok) bool) {
	eachOpMax(content, contentArgs, f)
}

func eachOpMax(content []byte, maxArgs int, f func(op string, args []tok) bool) {
	stop := false
	eachOpSpan(content, maxArgs, func(op string, args []tok, _ []byte) {
		if !stop && !f(op, args) {
			stop = true
		}
	})
}

// eachOpSpan calls f with every operator, its operands and the bytes they were read from (ISO 32000-1 7.8.2); an inline image comes
// as one operator BI whose bytes run to its EI.
func eachOpSpan(content []byte, maxArgs int, f func(op string, args []tok, span []byte)) {
	l := &lexer{b: content}
	var args []tok
	start := -1
	for {
		l.skipSpace()
		if start < 0 {
			start = l.pos
		}
		t, ok := l.next(0)
		if !ok {
			return
		}
		if t.kind != tokOp {
			if len(args) < maxArgs {
				args = append(args, t)
			}
			continue
		}
		op := string(t.str)
		if op == "BI" {
			for {
				k, ok := l.next(0)
				if !ok || (k.kind == tokOp && string(k.str) == "ID") {
					break
				}
			}
			l.skipInlineImage()
		}
		f(op, args, content[start:l.pos])
		args = args[:0]
		start = -1
	}
}
