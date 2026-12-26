// Macros que fazem instruções.
.macro pedir numero, a, b, c
  .ifnb \c
  mov x2, \c
  .endif
  .ifnb \b
  mov x1, \b
  .endif
  .ifnb \a
  mov x0, \a
  .endif
  mov x8, #\numero
  svc #0
.endm
.macro guarda regs:vararg
 .irp r, \regs
 str \r, [sp, #-16]!
 .endr
.endm
.macro volta_ate reg, fim
9\@:
 add \reg, \reg, #1
 cmp \reg, \fim
 b.lt 9\@b
.endm
.macro fun nome
 \nome\():
.endm
fun ola
 pedir 4, #1, #2
 pedir 5 #1
 pedir 7, , , x9
 guarda x19, x20,x30
 volta_ate x1, #10
 volta_ate x2, #20
 .set k, 3
 mov x5, #k
 .set k, k+1
 mov x5, #k
 k = k * 2
 mov x5, #k
 mov x5, #(k == 8) & 5
 .rept 3
 .rept 2
 add x0, x0, #k
 .endr
 k = k+1
 .endr
 .macro fora
   .macro dentro x
     mov x7, #\x
   .endm
   dentro 3
 .endm
 fora
 dentro 9
 .ifdef k
 .if k > 100
 nop
 .else
  .ifndef zz
  isb
  .endif
 .endif
 .endif
 ldr x3, =k*0x12345
 b ola
