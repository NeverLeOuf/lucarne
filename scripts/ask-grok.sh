#!/usr/bin/env bash
# Interroge Grok (API xAI) depuis le terminal. La clé vient de XAI_API_KEY : jamais d'un fichier, jamais affichée.
set -euo pipefail

usage() {
  cat <<'FIN'
Usage : scripts/ask-grok.sh <mode> [options] "question"      (ou « - » pour lire la question sur l'entrée standard)

  x       veille en temps réel sur X, sources à l'appui
  roast   critique sans filtre d'une interface ou d'une ergonomie
  idees   gestes et raccourcis inédits

Options
  --jours N          x : ne remonte pas plus loin que N jours (30 d'office)
  --comptes a,b      x : seulement ces comptes, sans @ (20 au plus)
  --essai            montre la requête sans rien envoyer

Variables : XAI_API_KEY (obligatoire), XAI_MODEL (grok-4.7 d'office)
La question part chez xAI : pas de nom, d'adresse, de clé ni de donnée personnelle dedans.
FIN
}
die() { echo "ask-grok : $*" >&2; exit "${code:-1}"; }

mode=${1:-}
case $mode in
  x | roast | idees) shift ;;
  "" | -h | --help) usage; exit 0 ;;
  *) usage >&2; code=2 die "mode inconnu : $mode" ;;
esac

days=30 handles="" dry="" question=""
while (($#)); do
  case $1 in
    --jours) days=${2:-}; shift 2 || code=2 die "--jours attend un nombre" ;;
    --comptes) handles=${2:-}; shift 2 || code=2 die "--comptes attend une liste" ;;
    --essai) dry=1; shift ;;
    -) question=$(cat); shift ;;
    --*) code=2 die "option inconnue : $1" ;;
    *) question+="${question:+ }$1"; shift ;;
  esac
done
[[ $days =~ ^[1-9][0-9]{0,3}$ ]] || code=2 die "--jours attend un nombre de jours"
[[ -n ${question//[[:space:]]/} ]] || code=2 die "il manque la question"
for tool in curl jq; do command -v "$tool" >/dev/null || die "il manque $tool"; done

base="Tu conseilles l'équipe de Lucarne, un shell de bureau (barre, encoche, recherche) pour Linux KDE et Windows 11. Réponds en français, en 400 mots au plus. Distingue ce que tu as vérifié de ce que tu supposes."
case $mode in
  x) role="$base Cherche sur X des publications récentes. Cite chaque affirmation avec son lien et sa date. Si tu ne trouves rien de solide, dis-le." ;;
  roast) role="$base Critique sans ménagement la proposition : ce qui est surchargé, inutile, déjà vu ou pénible au quotidien. Classe du plus grave au moins grave, et donne pour chaque point ce qu'il faut supprimer ou simplifier. Aucun compliment de politesse." ;;
  idees) role="$base Propose cinq gestes ou raccourcis inédits. Pour chacun : le geste, ce qu'il déclenche, pourquoi il s'apprend seul, son équivalent au clavier, et son plus gros risque." ;;
esac

# « store » à faux : xAI ne garde pas l'échange pour le relire plus tard.
body=$(jq -n --arg model "${XAI_MODEL:-grok-4.7}" --arg role "$role" --arg q "$question" --arg mode "$mode" \
  --arg from "$(date -u -d "$days days ago" +%F)" --arg handles "$handles" '
  {model: $model, store: false, input: [{role: "system", content: $role}, {role: "user", content: $q}]}
  + if $mode == "x" then
      {tools: [{type: "x_search", from_date: $from}
        + ($handles | split(",") | map(gsub("[@ ]"; "") | select(. != ""))
           | if length > 0 then {allowed_x_handles: .} else {} end)]}
    else {} end')
if [[ -n $dry ]]; then jq . <<<"$body"; exit 0; fi

[[ -n ${XAI_API_KEY:-} ]] || code=3 die "XAI_API_KEY n'est pas définie. Une clé se crée sur https://console.x.ai"

# L'en-tête passe par un descripteur : la clé n'apparaît pas dans la liste des processus.
out=$(curl -sS --max-time 240 -w '\n%{http_code}' https://api.x.ai/v1/responses \
  -H 'Content-Type: application/json' -H @<(printf 'Authorization: Bearer %s\n' "$XAI_API_KEY") \
  --data-binary @- <<<"$body") || die "xAI est injoignable"
status=${out##*$'\n'} out=${out%$'\n'*}
if [[ $status != 200 ]]; then
  die "xAI a répondu $status : $(jq -r '(.error | if type == "object" then .message else . end) // "sans détail"' <<<"$out" 2>/dev/null || echo "réponse illisible")"
fi
text=$(jq -r '[.output[]? | select(.type == "message") | .content[]? | select(.type == "output_text") | .text] | join("\n")' <<<"$out")
[[ -n $text ]] || die "réponse vide"
printf '%s\n' "$text"
jq -r '[.output[]?.content[]?.annotations[]? | select(.type == "url_citation") | .url] | unique
  | if length > 0 then "\nSources :", (.[] | "- " + .) else empty end' <<<"$out"
