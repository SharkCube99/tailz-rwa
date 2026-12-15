import { labPrefix } from "@stellar-scaffold/app-lib"
import React from "react"
import { Link } from "react-router-dom"
import styles from "./Home.module.css"

// Placeholder until the Phase 4 dashboard. Primary text follows the
// plain-English UI rule in CLAUDE.md.
const Home: React.FC = () => (
	<div className={styles.Home}>
		<div>
			<h1>Tailz</h1>
			<p>
				Safe prices for tokenized funds. Tailz only reports a fund&apos;s
				price when it has been checked against its official schedule, how
				fast the fund can really move, and what the token actually sells for.
			</p>
			<p>The full dashboard is on its way.</p>
		</div>

		<section className={styles.cards}>
			<div className="card">
				<p>
					Try the price checks directly in the{" "}
					<Link to="/debug">Contract Explorer</Link>
				</p>
			</div>
			<div className="card">
				<p>
					Browse recent activity in the{" "}
					<Link to={labPrefix()}>Transaction Explorer</Link>
				</p>
			</div>
		</section>
	</div>
)

export default Home
