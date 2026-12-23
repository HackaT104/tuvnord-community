-- Community chỉ đọc database LMS nên không đánh dấu được mã đăng nhập đã dùng ở bên đó; ghi ở đây để mỗi mã dùng đúng một lần.
CREATE TABLE sso_used_codes (
  code_hash  bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
  used_at    timestamptz NOT NULL DEFAULT now()
);
