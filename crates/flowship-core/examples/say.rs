//! Prints the spoken form of each line of standard input, as the Phonon voices get it.
//! `echo "It's 72°F." | cargo run -q -p flowship-core --example say`

fn main() {
    for line in std::io::stdin().lines().map_while(Result::ok) {
        println!("{}", flowship_core::spoken::say_for_model(&line).text);
    }
}
