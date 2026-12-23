#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcEvaluation {
    pub formatted_result: String,
    pub normalized_expr: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Ident(String),
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut dot_count = 0;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    if bytes[i] == b'.' {
                        dot_count += 1;
                        if dot_count > 1 {
                            return None;
                        }
                    }
                    i += 1;
                }
                let slice = &input[start..i];
                if slice == "." {
                    return None;
                }
                let num = slice.parse::<f64>().ok()?;
                tokens.push(Token::Number(num));
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                tokens.push(Token::Ident(input[start..i].to_ascii_lowercase()));
            }
            _ => return None,
        }
    }

    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    has_operation: bool,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self {
            tokens,
            pos: 0,
            has_operation: false,
        }
    }

    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Plus => {
                    self.next();
                    let rhs = self.parse_term()?;
                    self.has_operation = true;
                    lhs += rhs;
                }
                Token::Minus => {
                    self.next();
                    let rhs = self.parse_term()?;
                    self.has_operation = true;
                    lhs -= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Star => {
                    self.next();
                    let rhs = self.parse_power()?;
                    self.has_operation = true;
                    lhs *= rhs;
                }
                Token::Slash => {
                    self.next();
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    self.has_operation = true;
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.next();
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    self.has_operation = true;
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_power()?;
            self.has_operation = true;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            Token::Plus => {
                self.next();
                self.parse_unary()
            }
            Token::Minus => {
                self.next();
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Number(n) => Some(*n),
            Token::LParen => {
                let val = self.parse_expr()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return None;
                }
                Some(val)
            }
            Token::Ident(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "sqrt" => {
                    if !matches!(self.next(), Some(Token::LParen)) {
                        return None;
                    }
                    let arg = self.parse_expr()?;
                    if !matches!(self.next(), Some(Token::RParen)) || arg < 0.0 {
                        return None;
                    }
                    self.has_operation = true;
                    Some(arg.sqrt())
                }
                "abs" => {
                    if !matches!(self.next(), Some(Token::LParen)) {
                        return None;
                    }
                    let arg = self.parse_expr()?;
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return None;
                    }
                    self.has_operation = true;
                    Some(arg.abs())
                }
                _ => None,
            },
            _ => None,
        }
    }
}

fn format_number(val: f64) -> Option<String> {
    if !val.is_finite() {
        return None;
    }
    if val.abs() < 1e-12 {
        return Some("0".to_string());
    }
    if (val - val.round()).abs() < 1e-10 && val.abs() < 1e15 {
        return Some((val.round() as i64).to_string());
    }
    let raw = format!("{val:.10}");
    let trimmed = raw.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        Some("0".to_string())
    } else {
        Some(trimmed.to_string())
    }
}

pub fn evaluate_expression(query: &str) -> Option<CalcEvaluation> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize(trimmed)?;
    let mut parser = Parser::new(&tokens);
    let value = parser.parse_expr()?;
    if parser.pos != tokens.len() || !parser.has_operation {
        return None;
    }
    let formatted_result = format_number(value)?;
    Some(CalcEvaluation {
        formatted_result,
        normalized_expr: trimmed.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_precedence_parentheses_powers_and_functions() {
        assert_eq!(
            evaluate_expression("125 * 48").unwrap().formatted_result,
            "6000"
        );
        assert_eq!(
            evaluate_expression("(1920 - 640) / 2")
                .unwrap()
                .formatted_result,
            "640"
        );
        assert_eq!(
            evaluate_expression("2^10 + sqrt(144) - abs(-5)")
                .unwrap()
                .formatted_result,
            "1031"
        );
        assert_eq!(
            evaluate_expression("17 % 5").unwrap().formatted_result,
            "2"
        );
        assert_eq!(
            evaluate_expression("pi * 0").unwrap().formatted_result,
            "0"
        );
    }

    #[test]
    fn eliminates_floating_point_noise_and_trailing_zeros() {
        assert_eq!(
            evaluate_expression("0.1 + 0.2").unwrap().formatted_result,
            "0.3"
        );
        assert_eq!(
            evaluate_expression("10 / 4").unwrap().formatted_result,
            "2.5"
        );
        assert_eq!(
            evaluate_expression("-0 * 5").unwrap().formatted_result,
            "0"
        );
    }

    #[test]
    fn rejects_standalone_numbers_app_names_and_invalid_math() {
        assert!(evaluate_expression("").is_none());
        assert!(evaluate_expression("42").is_none());
        assert!(evaluate_expression("-7").is_none());
        assert!(evaluate_expression("(42)").is_none());
        assert!(evaluate_expression("7-Zip").is_none());
        assert!(evaluate_expression("10 / 0").is_none());
        assert!(evaluate_expression("10 % 0").is_none());
        assert!(evaluate_expression("sqrt(-4)").is_none());
        assert!(evaluate_expression("2 ^ 10000").is_none());
    }
}
