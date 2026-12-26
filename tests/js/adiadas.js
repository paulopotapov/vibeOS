// Funções que só se compilam quando são chamadas: o que usam de fora tem de lá estar na mesma.
var total = 0;
let base = 10;
const fixed = 3;

function outer(seed) {
    let count = seed;
    const step = () => {
        const deeper = function () {
            const deepest = (more = () => count + base) => { count += fixed; return more() + arguments.length; };
            return deepest() + this.tag + "                                                        ";
        };
        return deeper.call({ tag: "-eu" }, 1, 2, 3).trim();
    };
    return [step(), step(), count];
}
print(outer(1));

const factorial = function again(number) { return number < 2 ? 1 : number * again(number - 1); /* chama-se a si própria, e é comprida que chegue para ficar para depois ........................ */ };
print(factorial(6), factorial.name, factorial.length);

class Animal {
    #legs;
    kind = "bicho";
    noise = () => this.kind + " faz " + this.#legs + " barulhos, contando as patas uma a uma, devagar";
    constructor(legs) { this.#legs = legs; total += 1; /* um comentário comprido para o construtor ficar para depois ........................................ */ }
    get legs() { return this.#legs; }
    describe() { return `${this.constructor.name}: ${[1, 2, 3].map(n => n * this.#legs + base).join(",")} e ${(() => `${this.kind}`)()}`; }
    static make(legs) { return new this(legs); }
}
class Dog extends Animal {
    constructor() {
        const before = "antes de super, num construtor derivado que também é comprido que chegue para esperar ..........";
        super(4);
        this.before = before.slice(0, 5);
    }
    describe() { const up = () => super.describe(); return up() + " (cão) " + this.before + "                                     "; }
}
print(Dog.make(4).describe().trim(), total);
print(new Dog().noise(), new Animal(2).legs);
print(Animal.prototype.describe.toString().slice(0, 30));

function* numbers(limit) { for (let i = 0; i < limit; i++) { const got = yield i * base; if (got) { limit = got; } } return "fim da contagem, que é comprida"; }
const it = numbers(3);
print(it.next().value, it.next(5).value, [...it]);

async function later(value) { const twice = async x => { await null; return x * 2 + fixed + "                                                                      ".length; }; return await twice(value); }
later(4).then(value => print("depois", value));

(function () {
    const inside = 7;
    function hoisted() { return later2() + inside + "                                                                                              ".length; }
    print(hoisted());
    function later2() { try { return missing.name; } catch (error) { return error.constructor.name + " " + inside + " .................................................................. "; } }
})();

function fails() {
    const object = {};
    object.deep.name = 1; // tem de dizer a linha certa mesmo compilada tarde, com um corpo comprido ......
}
try { fails(); } catch (error) { print(error.constructor.name, error.stack.split("\n").length > 1); }

const table = { "a": (x, y = x + base) => { return { x, y, total, sum: x + y + total + fixed, note: "um objeto feito por uma seta adiada ........" }; } };
print(JSON.stringify(table.a(1)));
print([3, 1, 2].sort((a, b) => { const difference = a - b; /* comentário comprido ................................................................. */ return difference; }));

// Nomes repetidos em alternativas diferentes de uma expressão regular.
print("2026".match(/(?<y>\d{4})-x|(?<y>\d{4})/).groups.y, "a-b".replace(/(?<k>a)-x|a-(?<k>b)/, "$<k>"));
