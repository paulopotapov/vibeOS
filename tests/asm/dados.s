// Valores, contas e macros que fazem dados.
.data
comeco:
.byte 3==3, 3!=3, 2<3, 2>=3, 1&&2, 0||0, 5||0, 3<>4, !0, !5
.byte 1+2==3, 1|2==3, 6&3+1, 2<<1+1, 1||0&&0, 8|1!=9
.set n, 1
.rept 3
.byte n
.set n, n*2
.endr
.byte n
.macro m a, b=7, c
.byte \a, \b
.ifnb \c
.ascii "\c"
.endif
.byte \@
.endm
m 1
m 2, 3
m 4, , "oi, tu"
m a=9, c=x
.irp r, 1, 2,3
.byte \r
.endr
.irpc r, 456
.byte \r
.endr
.macro v first, rest:vararg
.byte \first
.ifnb \rest
v \rest
.endif
.endm
v 1, 2, 3
.macro lab n
l\n\()_x: .byte \n
.endm
lab 5
.byte l5_x - comeco
m 1 2
.if n == 8
.byte 88
.elseif 1
.byte 77
.else
.byte 66
.endif
.ifc a, a
.byte 1
.endif
.ifc "a b", a b
.byte 2
.endif
cont .req x19
.text
mov cont, #1
mov CONT, #1
