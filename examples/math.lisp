; Recursive factorial & Fibonacci in S-expression Lisp -> Rust
(defn fact ((n int)) int
  (if (<= n 1)
    1
    (* n (fact (- n 1)))))

(defn fib ((n int)) int
  (if (<= n 1)
    n
    (+ (fib (- n 1)) (fib (- n 2)))))

(let a (fact 6))
(let b (fib 10))
(println "fact(6) =" a "fib(10) =" b)
(println "check:" (= (+ 2 3) 5))
