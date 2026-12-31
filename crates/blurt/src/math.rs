//! The `=` calculator.

pub fn eval(src: &str) -> Result<String, String> {
    let src = src.trim();
    let mut p = Parser {
        s: src.chars().collect(),
        i: 0,
        depth: 0,
    };
    let v = p.sum()?;
    p.ws();
    if p.i < p.s.len() {
        return Err(format!("Did not expect '{}'", p.s[p.i]));
    }
    if !v.0.is_finite() {
        return Err("No finite answer".into());
    }
    format_value(v)
}

/// A number and the base it should be displayed in.
type Val = (f64, u32);

fn format_value((v, base): Val) -> Result<String, String> {
    if base != 10 {
        if v.fract() != 0.0 || v.abs() > 9e15 {
            return Err("Only whole numbers have a hex or binary form".into());
        }
        let sign = if v < 0.0 { "-" } else { "" };
        let n = v.abs() as u64;
        return Ok(if base == 16 {
            format!("{sign}0x{n:X}")
        } else {
            format!("{sign}0b{n:b}")
        });
    }
    if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-9) {
        return Ok(format!("{v:e}"));
    }
    // Twelve significant digits hides noise such as 0.1+0.2.
    let digits = if v == 0.0 {
        0
    } else {
        (11 - v.abs().log10().floor() as i32).clamp(0, 20) as usize
    };
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    Ok(if s == "-0" { "0".into() } else { s.into() })
}

struct Parser {
    s: Vec<char>,
    i: usize,
    depth: u32,
}

impl Parser {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        let hit = self.s.get(self.i) == Some(&c);
        self.i += hit as usize;
        hit
    }
    fn sum(&mut self) -> Result<Val, String> {
        let mut a = self.product()?;
        loop {
            if self.eat('+') {
                a = (a.0 + self.product()?.0, 10)
            } else if self.eat('-') {
                a = (a.0 - self.product()?.0, 10)
            } else {
                return Ok(a);
            }
        }
    }
    fn product(&mut self) -> Result<Val, String> {
        let mut a = self.unary()?;
        loop {
            if self.eat('*') {
                a = (a.0 * self.unary()?.0, 10)
            } else if self.eat('/') {
                a = (a.0 / self.divisor()?, 10)
            } else if self.eat('%') {
                a = (a.0 % self.divisor()?, 10)
            } else {
                return Ok(a);
            }
        }
    }
    fn divisor(&mut self) -> Result<f64, String> {
        match self.unary()?.0 {
            0.0 => Err("Cannot divide by zero".into()),
            v => Ok(v),
        }
    }
    fn unary(&mut self) -> Result<Val, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("Too deeply nested".into());
        }
        let r = if self.eat('-') {
            self.unary().map(|v| (-v.0, v.1))
        } else if self.eat('+') {
            self.unary()
        } else {
            self.power()
        };
        self.depth -= 1;
        r
    }
    fn power(&mut self) -> Result<Val, String> {
        let a = self.atom()?;
        if self.eat('^') {
            Ok((a.0.powf(self.unary()?.0), 10))
        } else {
            Ok(a)
        }
    }
    fn atom(&mut self) -> Result<Val, String> {
        if self.eat('(') {
            let v = self.sum()?;
            return if self.eat(')') {
                Ok(v)
            } else {
                Err("Missing )".into())
            };
        }
        match self.s.get(self.i).copied() {
            None => Err("Something is missing at the end".into()),
            Some(c) if c.is_ascii_digit() || c == '.' => self.number(),
            Some(c) if c.is_ascii_alphabetic() => self.name(),
            Some(c) => Err(format!("Did not expect '{c}'")),
        }
    }
    fn number(&mut self) -> Result<Val, String> {
        let start = self.i;
        let radix = match (self.s[start], self.s.get(start + 1)) {
            ('0', Some('x' | 'X')) => 16,
            ('0', Some('b' | 'B')) => 2,
            _ => 10,
        };
        if radix != 10 {
            self.i += 2;
            while self
                .s
                .get(self.i)
                .is_some_and(|c| c.is_ascii_alphanumeric())
            {
                self.i += 1
            }
            let t: String = self.s[start + 2..self.i].iter().collect();
            return u64::from_str_radix(&t, radix)
                .map(|v| (v as f64, 10))
                .map_err(|_| "Bad number".into());
        }
        while let Some(&c) = self.s.get(self.i) {
            let exp_sign = (c == '+' || c == '-')
                && matches!(self.s[self.i - (self.i > start) as usize], 'e' | 'E');
            if c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E' || exp_sign {
                self.i += 1
            } else {
                break;
            }
        }
        let t: String = self.s[start..self.i].iter().collect();
        t.parse()
            .map(|v| (v, 10))
            .map_err(|_| format!("Bad number {t}"))
    }
    fn name(&mut self) -> Result<Val, String> {
        let start = self.i;
        while self
            .s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            self.i += 1
        }
        let n: String = self.s[start..self.i]
            .iter()
            .collect::<String>()
            .to_lowercase();
        match n.as_str() {
            "pi" => return Ok((std::f64::consts::PI, 10)),
            "e" => return Ok((std::f64::consts::E, 10)),
            _ => {}
        }
        if !self.eat('(') {
            return Err(format!("Unknown name {n}"));
        }
        let v = self.sum()?.0;
        if !self.eat(')') {
            return Err("Missing )".into());
        }
        let r = match n.as_str() {
            "hex" => return Ok((v, 16)),
            "bin" => return Ok((v, 2)),
            "dec" => v,
            "sqrt" => v.sqrt(),
            "abs" => v.abs(),
            "ln" => v.ln(),
            "log" => v.log10(),
            "log2" => v.log2(),
            "exp" => v.exp(),
            "sin" => v.sin(),
            "cos" => v.cos(),
            "tan" => v.tan(),
            "asin" => v.asin(),
            "acos" => v.acos(),
            "atan" => v.atan(),
            "round" => v.round(),
            "floor" => v.floor(),
            "ceil" => v.ceil(),
            "int" => v.trunc(),
            _ => return Err(format!("Unknown function {n}")),
        };
        Ok((r, 10))
    }
}

#[cfg(test)]
mod tests {
    use super::eval;
    #[test]
    fn answers() {
        for (q, a) in [
            ("12*34", "408"),
            ("3^6", "729"),
            ("1+2*3", "7"),
            ("(1+2)*3", "9"),
            ("-3^2", "-9"),
            ("2^3^2", "512"),
            ("2^-1", "0.5"),
            ("0.1+0.2", "0.3"),
            ("10%4", "2"),
            ("hex(1234)", "0x4D2"),
            ("0x4D2", "1234"),
            ("bin(5)", "0b101"),
            ("log(1000)", "3"),
            ("ln(e)", "1"),
            ("1/3", "0.333333333333"),
            ("1e3+1", "1001"),
            ("1e-3", "0.001"),
            ("5-5", "0"),
            (" 2 * ( 3 ) ", "6"),
            ("-hex(255)", "-0xFF"),
            ("123456789*1000", "123456789000"),
            ("2e+2", "200"),
            ("sqrt(2)^2", "2"),
        ] {
            assert_eq!(eval(q).as_deref(), Ok(a), "{q}");
        }
    }
    #[test]
    fn mistakes() {
        for q in [
            "", "1+", "(1", "1/0", "5%0", "foo(1)", "foo", "1 2", "sqrt(-1)", "hex(1.5)", "0xZZ",
            "1.2.3", "*", "9^9^9^9",
        ] {
            assert!(eval(q).is_err(), "{q}");
        }
        assert!(eval(&"(".repeat(100_000)).is_err());
        assert!(eval(&"-".repeat(100_000)).is_err());
    }
}
