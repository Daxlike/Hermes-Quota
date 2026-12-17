//! Reprise apres echec : rythme des nouvelles tentatives et decision d'ouvrir
//! (ou non) la connexion par navigateur. Pur, teste sous Linux.

/// Delais des tentatives rapprochees apres une erreur reseau ou serveur
/// (typiquement au demarrage de Windows, avant que le reseau soit pret).
pub const QUICK_RETRY_SECONDS: [u64; 4] = [10, 20, 40, 60];

/// Delai avant la prochaine tentative.
/// `failures` : nombre d'echecs consecutifs NON lies a la session (0 = succes).
/// Au-dela des tentatives rapprochees, on revient au rythme normal.
pub fn next_delay_seconds(failures: u32, normal_seconds: u64) -> u64 {
    if failures == 0 {
        return normal_seconds;
    }
    let index = (failures - 1) as usize;
    match QUICK_RETRY_SECONDS.get(index) {
        Some(delay) => (*delay).min(normal_seconds.max(1)),
        None => normal_seconds,
    }
}

/// Statut du renouvellement du jeton enregistre.
/// -1 : aucun jeton enregistre ; 0 : serveur injoignable ; sinon statut HTTP.
/// Vrai si l'echec justifie d'ouvrir la page de connexion : seulement quand il n'y
/// a pas de jeton, ou quand le serveur a repondu et refuse le jeton (4xx).
/// Jamais pour une panne reseau ou serveur (0, 5xx) : la session est peut-etre
/// encore valable, il suffit de reessayer.
pub fn refresh_failure_needs_login(status: i32) -> bool {
    status == -1 || (400..500).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rythme_des_tentatives() {
        assert_eq!(next_delay_seconds(0, 300), 300);
        assert_eq!(next_delay_seconds(1, 300), 10);
        assert_eq!(next_delay_seconds(2, 300), 20);
        assert_eq!(next_delay_seconds(3, 300), 40);
        assert_eq!(next_delay_seconds(4, 300), 60);
        assert_eq!(next_delay_seconds(5, 300), 300, "retour au rythme normal");
        assert_eq!(next_delay_seconds(50, 300), 300);
        // Rythme normal plus court que la tentative rapprochee : on ne ralentit jamais.
        assert_eq!(next_delay_seconds(4, 30), 30);
    }

    #[test]
    fn connexion_navigateur_seulement_si_session_refusee() {
        assert!(refresh_failure_needs_login(-1), "aucun jeton enregistre");
        assert!(refresh_failure_needs_login(401));
        assert!(refresh_failure_needs_login(400));
        assert!(!refresh_failure_needs_login(0), "reseau absent : reessayer");
        assert!(!refresh_failure_needs_login(503), "serveur indisponible : reessayer");
        assert!(!refresh_failure_needs_login(502));
        assert!(!refresh_failure_needs_login(200));
    }
}
