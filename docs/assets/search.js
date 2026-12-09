const form = document.querySelector("form[role=search]");
const input = document.querySelector("#guide-search");
const results = document.querySelector("#guide-results");
const noResults = document.querySelector("#guide-no-results");

function normalize(text) {
  return text.toLowerCase().normalize("NFD").replace(/\p{Diacritic}/gu, "");
}

const sections = Array.from(document.querySelectorAll("article > h2[id]"), (heading) => {
  const title = heading.textContent;
  let content = title;
  for (let element = heading.nextElementSibling; element && element.tagName !== "H2"; element = element.nextElementSibling) {
    content += " " + element.textContent;
  }
  return { id: heading.id, title, content: normalize(content) };
});

document.querySelector("article > h1 + p + ul")?.after(form);
form.hidden = false;
form.addEventListener("submit", (event) => event.preventDefault());
input.addEventListener("input", () => {
  results.replaceChildren();
  noResults.hidden = true;
  const query = normalize(input.value.trim());
  if (!query) return;

  const terms = query.split(/\s+/);
  const matches = sections.filter(({ content }) => terms.every((term) => content.includes(term)));
  for (const { id, title } of matches) {
    const item = document.createElement("li");
    const link = document.createElement("a");
    link.href = "#" + encodeURIComponent(id);
    link.textContent = title;
    item.append(link);
    results.append(item);
  }
  noResults.hidden = matches.length > 0;
});
