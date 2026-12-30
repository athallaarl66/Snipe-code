const search = document.getElementById('search');
const severity = document.getElementById('severity');
const count = document.getElementById('count');
const rows = Array.from(document.querySelectorAll('#results li'), row => ({
  row,
  level: row.querySelector('strong').textContent,
  text: Array.from(row.querySelectorAll('code'), code => code.textContent).join(' ').toLowerCase()
}));

function filter() {
  const query = search.value.trim().toLowerCase();
  let visible = 0;
  for (const { row, level, text } of rows) {
    row.hidden = (severity.value !== '' && level !== severity.value) || !text.includes(query);
    if (!row.hidden) visible++;
  }
  count.textContent = visible ? `${visible} of ${rows.length} shown` : 'No matches. Reset filters to show all findings.';
}

search.addEventListener('input', filter);
severity.addEventListener('change', filter);
document.getElementById('reset').addEventListener('click', () => {
  search.value = severity.value = '';
  filter();
  search.focus();
});
document.getElementById('filters').hidden = false;
filter();
